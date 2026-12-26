//! Replies and events: the two kinds of document a Director sends.

use crate::error::{Error, Result};
use crate::xml::Element;
use std::sync::Arc;

/// The reply to one request.
///
/// A reply with `result="1"` is **not** proof of success: faults carry it too, and the
/// Director acknowledges methods and parameters it then ignores. Use [`Response::ok`] /
/// [`Response::fault`] and, for writes, read the change back.
#[derive(Debug, Clone)]
pub struct Response {
    /// The method name the Director echoed.
    pub name: String,
    /// The `result` attribute, if present.
    pub result: Option<String>,
    /// The parsed document; the root is the `<c4soap>` element.
    pub root: Element,
    /// The document exactly as received (without the NUL).
    pub raw: String,
}

impl Response {
    /// Parse a reply document.
    pub fn parse(raw: String) -> Result<Response> {
        match Element::parse(&raw) {
            Ok(root) => Ok(Response::from_root(root, raw)),
            Err(e) => Err(Error::Xml {
                message: e.to_string(),
                raw,
            }),
        }
    }

    /// Wrap an already parsed document.
    pub fn from_root(root: Element, raw: String) -> Response {
        Response {
            name: root.attr("name").unwrap_or("").to_string(),
            result: root.attr("result").map(str::to_string),
            root,
            raw,
        }
    }

    /// The Director's error text if this reply reports a failure. Three shapes are seen live,
    /// all of them with `result="1"`:
    /// `<fault><error>..</error></fault>` (unknown method and most errors), an `<error>`
    /// directly under the root (for example `AddDevice` without a driver), and a
    /// `<fail>..</fail>` under the root (for example `RegisterEventListener` with an unknown
    /// event). The Python client only looks at the first two.
    pub fn fault(&self) -> Option<&str> {
        if let Some(t) = self.root.find_text("fault/error") {
            if !t.is_empty() {
                return Some(t);
            }
        }
        for tag in ["error", "fail"] {
            match self.root.child_text(tag) {
                Some(t) if !t.is_empty() => return Some(t),
                _ => {}
            }
        }
        None
    }

    /// `result == "1"` and no fault. Necessary for success, not sufficient: the Director
    /// also answers a clean, often empty, reply to params it ignored. Read writes back.
    pub fn ok(&self) -> bool {
        self.result.as_deref() == Some("1") && self.fault().is_none()
    }

    /// True when the reply has no body at all (`<c4soap name=".." result="1"/>`). Reads
    /// answer like this when the thing asked for does not exist or a param was not understood.
    pub fn is_empty(&self) -> bool {
        self.root.children.is_empty() && self.root.text.trim().is_empty()
    }

    /// True when the body is `<success/>`, the acknowledgement some methods send.
    pub fn is_success(&self) -> bool {
        self.root.child("success").is_some()
    }

    /// Turn a fault (or a result other than `"1"`) into an `Err`.
    pub fn check(self) -> Result<Response> {
        if let Some(f) = self.fault() {
            return Err(Error::Fault {
                method: self.name.clone(),
                message: f.to_string(),
            });
        }
        if self.result.as_deref() != Some("1") {
            return Err(Error::Fault {
                method: self.name.clone(),
                message: format!("result={}", self.result.as_deref().unwrap_or("(none)")),
            });
        }
        Ok(self)
    }

    /// The root's own text, trimmed. Scalar replies put their value here
    /// (`IsProjectLocked` -> `0`, `GetTimezone` -> a zone name, `AddItem` -> the new id).
    pub fn text(&self) -> &str {
        self.root.text.trim()
    }

    /// The new id an `Add*` call returns in the reply body, if the body is a whole number.
    pub fn ret_id(&self) -> Option<i64> {
        let t = self.text();
        let digits = t.strip_prefix('-').unwrap_or(t);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            t.parse().ok()
        } else {
            None
        }
    }

    /// The new device id of an `AddDevice` reply. `AddDevice` does not answer a bare number
    /// like `AddItem`; the reply seen live is `<devices><protocol>559</protocol></devices>`
    /// and the new device is the `<protocol>` id. Falls back to [`Response::ret_id`].
    pub fn added_device_id(&self) -> Option<i64> {
        let t = self.root.find_text("devices/protocol").unwrap_or("").trim();
        if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) {
            return t.parse().ok();
        }
        self.ret_id()
    }

    /// Every id an `AddDevice` reply lists under `<devices>` (the protocol item first).
    pub fn added_device_ids(&self) -> Vec<i64> {
        match self.root.child("devices") {
            Some(dev) => dev
                .children
                .iter()
                .map(|e| e.text.trim())
                .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
                .filter_map(|t| t.parse().ok())
                .collect(),
            None => Vec::new(),
        }
    }

    /// The first child element of the reply (the payload for most reads).
    pub fn body(&self) -> Option<&Element> {
        self.root.children.first()
    }

    /// Everything between the root's start and end tags, exactly as received. Use this to
    /// round-trip a payload (a scene, a schedule entry) without re-serializing it.
    pub fn body_raw(&self) -> &str {
        body_raw(&self.raw)
    }

    /// The reply as compact JSON (see [`Element::to_json`]) plus `ok` and `fault`.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "ok": self.ok(),
            "fault": self.fault(),
            "body": self.root.to_json(),
        })
    }
}

fn body_raw(raw: &str) -> &str {
    let Some(start_end) = find_tag_end(raw) else { return "" };
    if raw[..start_end].ends_with("/>") {
        return "";
    }
    match raw.rfind("</") {
        Some(end) if end >= start_end => &raw[start_end..end],
        _ => "",
    }
}

/// Byte offset just past the `>` that ends the first start tag (quotes respected).
fn find_tag_end(raw: &str) -> Option<usize> {
    let open = raw.find("<c4soap")?;
    let mut quote: Option<u8> = None;
    for (i, &b) in raw.as_bytes().iter().enumerate().skip(open) {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i + 1),
            None => {}
        }
    }
    None
}

/// An unsolicited document from the Director (`async="1"`): `OnAlive`, `OnDataToUI`,
/// `OnVariableChanged`, `OnNetworkBindingRemoved`, ... Cheap to clone.
#[derive(Debug, Clone)]
pub struct Event {
    /// Event name, for example `OnDataToUI`.
    pub name: String,
    /// The parsed document; the root is the `<c4soap>` element, its children are `<param>`s.
    pub root: Arc<Element>,
    /// The document exactly as received.
    pub raw: Arc<str>,
}

impl Event {
    /// Parse an event document.
    pub fn parse(raw: String) -> Result<Event> {
        match Element::parse(&raw) {
            Ok(root) => Ok(Event::from_root(root, raw)),
            Err(e) => Err(Error::Xml {
                message: e.to_string(),
                raw,
            }),
        }
    }

    /// Wrap an already parsed document.
    pub fn from_root(root: Element, raw: String) -> Event {
        Event {
            name: root.attr("name").unwrap_or("").to_string(),
            root: Arc::new(root),
            raw: Arc::from(raw),
        }
    }

    /// The `<param name="..">` element with this name.
    pub fn param(&self, name: &str) -> Option<&Element> {
        self.root.children_named("param").find(|p| p.attr("name") == Some(name))
    }

    /// The text of a param (for scalar params such as `iddevice`, `status`, `time`).
    pub fn param_text(&self, name: &str) -> Option<&str> {
        self.param(name).map(|p| p.text.as_str())
    }

    /// A param parsed as an integer.
    pub fn param_i64(&self, name: &str) -> Option<i64> {
        self.param_text(name).and_then(|t| t.trim().parse().ok())
    }

    /// The `iddevice` param, when the event is about one device.
    pub fn device_id(&self) -> Option<i64> {
        self.param_i64("iddevice")
    }

    /// Compact JSON: `{ "name": .., "params": { name: value-or-tree } }`, ready for a WebSocket.
    pub fn to_json(&self) -> serde_json::Value {
        let mut params = serde_json::Map::new();
        for p in self.root.children_named("param") {
            let key = p.attr("name").unwrap_or("").to_string();
            let value = if p.children.is_empty() {
                serde_json::Value::String(p.text.clone())
            } else if p.children.len() == 1 && p.text.trim().is_empty() {
                let c = &p.children[0];
                let mut m = serde_json::Map::new();
                m.insert(c.name.clone(), c.to_json());
                serde_json::Value::Object(m)
            } else {
                let mut copy = (*p).clone();
                copy.attrs.clear();
                copy.to_json()
            };
            params.insert(key, value);
        }
        serde_json::json!({ "name": self.name, "params": params })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resp(s: &str) -> Response {
        Response::parse(s.to_string()).unwrap()
    }

    #[test]
    fn plain_reply_is_ok() {
        let r = resp("<c4soap name=\"IsProjectLocked\" result=\"1\">0</c4soap>");
        assert_eq!(r.name, "IsProjectLocked");
        assert_eq!(r.result.as_deref(), Some("1"));
        assert!(r.ok());
        assert_eq!(r.fault(), None);
        assert_eq!(r.text(), "0");
        assert_eq!(r.ret_id(), Some(0));
        assert_eq!(r.body_raw(), "0");
    }

    #[test]
    fn fault_carries_result_1_but_is_not_ok() {
        let r = resp("<c4soap name=\"Nope\" result=\"1\"><fault><error>Error occurred while handling request: Unknown or invalid method</error><majorversion>3</majorversion></fault></c4soap>");
        assert_eq!(r.result.as_deref(), Some("1"));
        assert!(!r.ok());
        assert_eq!(
            r.fault(),
            Some("Error occurred while handling request: Unknown or invalid method")
        );
        assert!(matches!(r.check(), Err(Error::Fault { .. })));
    }

    #[test]
    fn direct_error_child_is_a_fault() {
        let r = resp("<c4soap name=\"AddDevice\" result=\"1\"><error>No driver specified</error></c4soap>");
        assert!(!r.ok());
        assert_eq!(r.fault(), Some("No driver specified"));
    }

    #[test]
    fn fail_child_is_a_fault_too() {
        let r = resp("<c4soap name=\"RegisterEventListener\" result=\"1\"><fail>Unknown event</fail></c4soap>");
        assert!(!r.ok());
        assert_eq!(r.fault(), Some("Unknown event"));
        let good = resp("<c4soap name=\"RegisterEventListener\" result=\"1\"><success/></c4soap>");
        assert!(good.ok() && good.is_success() && !good.is_empty());
    }

    #[test]
    fn empty_reply_is_ok_but_empty() {
        let r = resp("<c4soap name=\"GetItem\" result=\"1\"/>");
        assert!(r.ok());
        assert!(r.is_empty());
        assert!(!resp("<c4soap name=\"Ping\" result=\"1\">Ping</c4soap>").is_empty());
    }

    #[test]
    fn result_other_than_1_is_not_ok() {
        assert!(!resp("<c4soap name=\"X\" result=\"0\"/>").ok());
        assert!(!resp("<c4soap name=\"X\"/>").ok());
        assert!(resp("<c4soap name=\"X\" result=\"0\"/>").check().is_err());
    }

    #[test]
    fn ret_id_only_for_whole_numbers() {
        assert_eq!(
            resp("<c4soap name=\"AddItem\" result=\"1\">542</c4soap>").ret_id(),
            Some(542)
        );
        assert_eq!(
            resp("<c4soap name=\"AddItem\" result=\"1\"> -1 </c4soap>").ret_id(),
            Some(-1)
        );
        assert_eq!(
            resp("<c4soap name=\"AddItem\" result=\"1\">abc</c4soap>").ret_id(),
            None
        );
        assert_eq!(
            resp("<c4soap name=\"AddItem\" result=\"1\"><success/></c4soap>").ret_id(),
            None
        );
        assert_eq!(
            resp("<c4soap name=\"GetLatitude\" result=\"1\">28.06</c4soap>").ret_id(),
            None
        );
    }

    #[test]
    fn add_device_reply_ids() {
        let r = resp("<c4soap name=\"AddDevice\" result=\"1\"><devices><protocol>559</protocol><proxy>560</proxy></devices></c4soap>");
        assert_eq!(r.added_device_id(), Some(559));
        assert_eq!(r.added_device_ids(), vec![559, 560]);
        assert_eq!(r.ret_id(), None);
        let plain = resp("<c4soap name=\"AddDevice\" result=\"1\">77</c4soap>");
        assert_eq!(plain.added_device_id(), Some(77));
        assert!(plain.added_device_ids().is_empty());
    }

    #[test]
    fn body_raw_is_exact() {
        let r = resp(
            "<c4soap name=\"SendToDevice\" result=\"1\"><AdvScene><name>A &amp; B</name><x></x></AdvScene></c4soap>",
        );
        assert_eq!(r.body_raw(), "<AdvScene><name>A &amp; B</name><x></x></AdvScene>");
        assert_eq!(r.body().unwrap().name, "AdvScene");
        assert_eq!(resp("<c4soap name=\"GetNetworkBinding\" result=\"1\"/>").body_raw(), "");
    }

    #[test]
    fn bad_xml_keeps_the_raw_document() {
        match Response::parse("<c4soap name=\"X\"><a></c4soap>".to_string()) {
            Err(Error::Xml { raw, .. }) => assert!(raw.starts_with("<c4soap")),
            other => panic!("expected an XML error, got {other:?}"),
        }
    }

    #[test]
    fn event_params() {
        let e = Event::parse(
            "<c4soap async=\"1\" name=\"OnDataToUI\" result=\"0\"><param name=\"iddevice\" type=\"ulong\">32</param>\
             <param name=\"data\" type=\"xml\"><audio_delay><ms>5</ms></audio_delay></param>\
             <param name=\"time\" type=\"ulong\">1797920348</param></c4soap>"
                .to_string(),
        )
        .unwrap();
        assert_eq!(e.name, "OnDataToUI");
        assert_eq!(e.device_id(), Some(32));
        assert_eq!(e.param_i64("time"), Some(1797920348));
        assert_eq!(e.param("data").unwrap().children[0].name, "audio_delay");
        let j = e.to_json();
        assert_eq!(j["name"], "OnDataToUI");
        assert_eq!(j["params"]["iddevice"], "32");
        assert_eq!(j["params"]["data"]["audio_delay"]["ms"], "5");
    }
}
