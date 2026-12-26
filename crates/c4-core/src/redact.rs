//! Takes secrets out of anything that is going to be written down: passwords, tokens, keys,
//! certificates, PINs and Wi-Fi passphrases, by the name they stand next to or by their shape.
//!
//! The log uses it on every entry, whoever writes it.

use crate::xml::Element;
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::{LazyLock, RwLock};

/// Stands where a secret was.
pub const HIDDEN: &str = "[hidden]";
/// Names whose values are never written down.
pub fn is_secret(name: &str) -> bool {
    let low = name.to_lowercase();
    let n: String = low.chars().filter(|c| c.is_alphanumeric()).collect();
    [
        "password",
        "passwd",
        "passphrase",
        "passcode",
        "secret",
        "token",
        "credential",
        "privatekey",
        "apikey",
        "netkey",
        "networkkey",
        "securitykey",
        "linkkey",
        "encryptionkey",
        "sharedkey",
        "psk",
        "certificate",
        "usercode",
        "accesscode",
        "lockcode",
        "pincode",
        "doorcode",
        "cookie",
        "authorization",
    ]
    .iter()
    .any(|s| n.contains(s))
        || matches!(n.as_str(), "pin" | "pwd" | "pass" | "auth" | "cert" | "jwt" | "wpa")
        || low.ends_with("_key")
        || low.ends_with(" key")
        || low.ends_with("-key")
        || low.ends_with("_pin")
        || low.ends_with(" pin")
}
/// Settings a driver itself calls a password (`<password>true</password>`), whatever their name is, and the rules
/// that find them in a text. The controller sends their values in the clear.
static MARKED: LazyLock<RwLock<(BTreeSet<String>, Vec<Regex>)>> = LazyLock::new(Default::default);
/// Remember which settings are passwords. Call it with everything that holds drivers: `GetItems`, a `driver.xml`.
pub fn learn(root: &Element) {
    let new: Vec<String> = root
        .iter("property")
        .filter(|p| p.child_text("password").is_some_and(|t| t.trim().eq_ignore_ascii_case("true")))
        .filter_map(|p| Some(p.child_text("name")?.trim().to_string()))
        .filter(|n| n.chars().count() > 1 && !is_secret(n) && !marked(n))
        .collect();
    if new.is_empty() { return }
    let mut m = MARKED.write().unwrap();
    m.0.extend(new);
    let any = m.0.iter().map(|n| regex::escape(n)).collect::<Vec<_>>().join("|");
    m.1 = [
        // <name>Door Word</name><value>x</value>
        format!(r"(?s)(<name>\s*(?:{any})\s*</name>(?:\s*<(?:type|readonly|default|password)[^>]*>[^<]*</[^>]*>)*\s*<value[^>]*>)(.*?)(</value>)"),
        // Name = Door Word, then Value = x
        format!(r"(?is)(<static>\s*(?:{any})\s*</static>\s*</value>\s*</param>\s*<param[^>]*>\s*<name>\s*value\s*</name>\s*<value[^>]*>\s*<static>)([^<]*)(<)"),
        // Door Word = x, in what a driver prints
        format!(r"(\b(?:{any})\s*[:=]\s*)([^<,;\n]+)()"),
    ]
    .iter()
    .filter_map(|r| Regex::new(r).ok())
    .collect();
}
fn marked(name: &str) -> bool { MARKED.read().unwrap().0.contains(name.trim()) }

static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    let word = r"(?:pass(?:word|wd|phrase|code)|secret|token|credential|private[ _-]?key|api[ _-]?key|(?:net|network|security|link|encryption|shared|zigbee|wi-?fi)[ _-]?key|psk|pwd|(?:user|access|lock|pin|door)[ _-]?code|authorization|cookie|jwt)";
    [
        (r"(?s)-----BEGIN [^-]+-----.*?(?:-----END [^-]+-----|$)".to_string(), HIDDEN),
        // <name>Password</name><value>x</value>, with other tags between them
        (format!(r"(?is)(<name>[^<]*{word}[^<]*</name>(?:\s*<(?:type|readonly|default)[^>]*>[^<]*</[^>]*>)*\s*<value[^>]*>)(.*?)(</value>)"), "${1}[hidden]${3}"),
        // A driver setting: Name = Password, then Value = x
        (format!(r"(?is)(<name>\s*name\s*</name>\s*<value[^>]*>(?:\s*<static>)?[^<]*{word}[^<]*(?:</static>\s*)?</value>\s*</param>\s*<param[^>]*>\s*<name>\s*value\s*</name>\s*<value[^>]*>(?:\s*<static>)?)([^<]+)"), "${1}[hidden]"),
        // <param name="Password" type="STRING">x</param> and name="Password" value="x"
        (format!(r#"(?is)(name\s*=\s*["'][^"']*{word}[^"']*["'][^>]*?value\s*=\s*["'])([^"']*)"#), "${1}[hidden]"),
        (format!(r#"(?is)(name\s*=\s*["'][^"']*{word}[^"']*["'][^>]*>(?:\s*<(?:value|static)[^>]*>)*)([^<]+)"#), "${1}[hidden]"),
        // <password>x</password>
        (format!(r"(?is)(<[\w:.-]*{word}[\w:.-]*(?:\s[^>]*)?>)([^<]+)(</)"), "${1}[hidden]${3}"),
        // password = x, "password": "x", password="x y"
        (format!(r#"(?i)({word}\w*\\?["']?\s*[:=]\s*)(\[hidden\]|\\?"(?:[^"\\]|\\[^"])*\\?"|'[^']*'|(?:bearer\s+|basic\s+)?[^\s,;&<>}})\]]+)"#), "${1}[hidden]"),
        (r"(?i)\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]{8,}".into(), "$1 [hidden]"),
        (r"\beyJ[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]+)*".into(), HIDDEN),
        // Sixteen bytes or more written in hex: a network key.
        (r"(?i)\b(?:[0-9a-f]{2}[ :-]){15,}[0-9a-f]{2}\b|\b(?:0x)?[0-9a-f]{32,}\b".into(), HIDDEN),
        // user:password@host
        (r"(://[^/\s:@]+:)[^@\s/]+@".into(), "${1}[hidden]@"),
    ].into_iter().map(|(r, to)| (Regex::new(&r).expect("rule"), to)).collect()
});
/// Take secrets out of any text.
pub fn text(s: &str) -> String {
    let mut out = s.to_string();
    for (r, to) in RULES.iter() {
        if let std::borrow::Cow::Owned(n) = r.replace_all(&out, *to) {
            out = n;
        }
    }
    for r in &MARKED.read().unwrap().1 {
        if let std::borrow::Cow::Owned(n) = r.replace_all(&out, "${1}[hidden]${3}") {
            out = n;
        }
    }
    out
}
/// Short words that can also be harmless ("pass: 3 of 4"): only hidden in what is sent to other people.
static SHORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)(\b(?:pin|pass|passwort|kennwort|pwd|auth)\b\\?["']?\s*[:=]\s*)(\\?"(?:[^"\\]|\\[^"])*\\?"|'[^']*'|[^\s,;&<>})\]]+)"#).expect("rule"));
/// [`text`], and what only might be a secret too. For a file that leaves this computer.
pub fn strict(s: &str) -> String { SHORT.replace_all(&text(s), "${1}[hidden]").into_owned() }
/// A mail address, with what the controller hangs on it when it names a connection: "Composer_<mail>_<computer>".
static MAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([\w.%+-]+)@(?:[A-Za-z0-9-]+\.)+([A-Za-z]{2,})(_[\w.-]+)?").expect("rule"));
/// Take people out of a text that is kept or shown as a log: mail addresses, and who is signed in on which computer.
///
/// Not a part of [`text`] and [`json`] on purpose. Those also clean what an AI reads, and an address that belongs to
/// the project (who gets the email of an agent) has to come through there: it would be written back as "[hidden]".
pub fn people(s: &str) -> String {
    if !s.contains('@') { return s.to_string() }
    MAIL.replace_all(s, |c: &regex::Captures| {
        // A picture for sharp screens: "logo@2x.png".
        if matches!(c[2].to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "svg" | "gif" | "webp") { return c[0].to_string() }
        if c.get(3).is_some() && c[1].starts_with("Composer") { return format!("Composer, signed in as {HIDDEN}") }
        HIDDEN.to_string()
    }).into_owned()
}
/// The text of a value, also where it stands in `{"value": {"static": "x"}}`.
fn says(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        Value::Object(o) => o.get("value").or(o.get("static")).or(o.get("#text")).and_then(says),
        _ => None,
    }
}
fn hide_value(v: &Value) -> Value {
    match v {
        Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), if matches!(k.as_str(), "value" | "static" | "#text") { hide_value(v) } else { v.clone() })).collect::<serde_json::Map<_, _>>().into(),
        _ => HIDDEN.into(),
    }
}
/// Take secrets out of the arguments or the result of an op: by the name of the field, and where
/// the name is itself a value (`{"name": "Password", "value": "x"}`).
pub fn json(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let named = o.iter().any(|(k, v)| {
                matches!(
                    k.to_lowercase().as_str(),
                    "name" | "property" | "field" | "param" | "key" | "label"
                ) && v.as_str().is_some_and(|n| is_secret(n) || marked(n))
            });
            Value::Object(
                o.iter()
                    .map(|(k, v)| {
                        let kl = k.to_lowercase();
                        let long_key = kl == "key"
                            && v.as_str()
                                .is_some_and(|s| s.len() >= 24 && !s.contains([' ', ':', '_']));
                        let hide = !v.is_null()
                            && !v.is_boolean()
                            && (is_secret(k)
                                || long_key
                                || named
                                    && matches!(
                                        kl.as_str(),
                                        "value" | "text" | "data" | "default" | "value2" | "value3"
                                    ));
                        (k.clone(), if hide { Value::String(HIDDEN.into()) } else { json(v) })
                    })
                    .collect(),
            )
        }
        Value::Array(a) => {
            let mut next = false;
            Value::Array(
                a.iter()
                    .map(|v| {
                        // ["Password", "x"], and {Name: Password}, {Value: x} one after the other.
                        let pair = v.is_object() && v["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("value"));
                        let hide = next && (a.len() == 2 && v.is_string() || pair);
                        next = says(v).is_some_and(|n| n.len() < 60 && (is_secret(n) || marked(n)));
                        if hide {
                            hide_value(v)
                        } else {
                            json(v)
                        }
                    })
                    .collect(),
            )
        }
        Value::String(s) => Value::String(text(s)),
        v => v.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PLANTED: &str = "hunter2-Zebra";
    #[test]
    fn a_file_for_others_hides_more() {
        for t in ["\"pin\":\"4711\"", "pass: \"4711 x\"", "passwort=4711", "PIN = 4711"] { assert!(!super::strict(t).contains("4711"), "{t}: {}", super::strict(t)) }
        assert_eq!(super::strict("spinning: 3, opinion=4"), "spinning: 3, opinion=4");
    }
    #[test]
    fn no_secret_survives_in_text() {
        for s in [
            "password=hunter2-Zebra",
            "Password: hunter2-Zebra, next",
            "{\"password\":\"hunter2-Zebra\"}",
            "{\\\"wifi_passphrase\\\":\\\"hunter2-Zebra x\\\"}",
            "token = 'hunter2-Zebra'",
            "<password>hunter2-Zebra</password>",
            "<name>Admin Password</name><type>STRING</type><value>hunter2-Zebra</value>",
            "<param name=\"Password\" type=\"STRING\">hunter2-Zebra</param>",
            "<param name=\"PASSWORD\"><value type=\"STRING\"><static>hunter2-Zebra</static></value></param>",
            "<x name='api key' value='hunter2-Zebra'/>",
            "Authorization: Bearer hunter2-Zebra-abcdef",
            "rtsp://admin:hunter2-Zebra@192.0.2.4/live",
            "-----BEGIN PRIVATE KEY-----\nhunter2-Zebra\n-----END PRIVATE KEY-----",
            "Zigbee key: hunter2-Zebra",
            "user_code=hunter2-Zebra",
            "<param><name>Name</name><value type=\"STRING\"><static>Password</static></value></param><param><name>Value</name><value type=\"STRING\"><static>hunter2-Zebra</static></value></param>",
        ] {
            let r = text(s);
            assert!(!r.contains(PLANTED), "{s}  ->  {r}");
        }
        for s in [
            "00112233445566778899aabbccddeeff",
            "00:11:22:33:44:55:66:77:88:99:aa:bb:cc:dd:ee:ff",
        ] {
            assert_eq!(text(&format!("net {s} end")), "net [hidden] end")
        }
        assert!(!text("sent eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abcdef").contains("eyJ"));
    }
    /// The messages of a sealed controller about a setting that its driver marks as a password.
    #[test]
    fn a_password_with_a_harmless_name_is_hidden_too() {
        let of = |name: &str| format!("<c4soap async=\"1\" name=\"OnDataToUI\"><param name=\"data\" type=\"xml\"><devicecommand><command>UPDATE_PROPERTY</command><params><param><name>Attribs</name><value type=\"NUMBER\"><static>0</static></value></param><param><name>Name</name><value type=\"STRING\"><static>{name}</static></value></param><param><name>Value</name><value type=\"STRING\"><static>{PLANTED}</static></value></param></params></devicecommand></param></c4soap>");
        let all = |name: &str| [
            of(name),
            format!("<properties><property><name>{name}</name><value>{PLANTED}</value><attribs>0</attribs></property></properties>"),
            format!("setting {name} = {PLANTED}"),
        ];
        assert!(all("Front Door Word").iter().all(|t| text(t).contains(PLANTED)), "nobody can know it yet");
        learn(&Element::parse("<item><devicedata><config><properties><property><name>Front Door Word</name><type>STRING</type><password>true</password></property><property><name>Speed</name><password>false</password></property></properties></config></devicedata></item>").unwrap());
        for name in ["Password", "Front Door Word"] {
            for t in all(name) {
                assert!(!text(&t).contains(PLANTED), "{}", text(&t));
                if let Ok(e) = Element::parse(&t) { let j = super::json(&e.to_json()).to_string(); assert!(!j.contains(PLANTED), "{j}") }
            }
        }
        assert!(all("Speed").iter().all(|t| text(t).contains(PLANTED)));
        assert!(super::json(&Element::parse(&of("Speed")).unwrap().to_json()).to_string().contains(PLANTED));
    }
    #[test]
    fn people_are_taken_out_of_a_log_and_not_out_of_what_is_read() {
        for (s, to) in [
            ("mail sent to ann.example+x@mail.example.com, 2 left @ 5 pm", "mail sent to [hidden], 2 left @ 5 pm"),
            ("<param name=\"name\" type=\"string\">Composer_ann@example.com_ANN-PC</param>", "<param name=\"name\" type=\"string\">Composer, signed in as [hidden]</param>"),
            ("Panel_ann@example.com_ANN-PC on", "[hidden] on"),
            ("a@b.example and c@d.example", "[hidden] and [hidden]"),
            ("volume @ 40", "volume @ 40"),
            ("a@b", "a@b"),
            ("icons/logo@2x.png", "icons/logo@2x.png"),
            ("rtsp://admin:[hidden]@192.0.2.4/live", "rtsp://admin:[hidden]@192.0.2.4/live"),
        ] {
            assert_eq!(people(s), to);
            assert_eq!(people(&people(s)), to);
        }
        // Who gets the emails of the project has to be readable, or it would be saved as "[hidden]".
        let v = json!({ "to": "ann@example.com", "subject": "Door open" });
        assert_eq!((super::json(&v), text("ann@example.com")), (v, "ann@example.com".to_string()));
    }
    #[test]
    fn ordinary_text_stays() {
        for s in [
            "renamed 12 to Kitchen Keypad",
            "GetItems 1331204 bytes",
            "key: cmd:ON",
            "Press the keypad button twice",
            "<name>Log Level</name><value>5 - Trace</value>",
        ] {
            assert_eq!(text(s), s)
        }
    }
    #[test]
    fn no_secret_survives_in_arguments() {
        let v = json!({ "id": 7, "name": "Password", "value": PLANTED, "values": { "Wifi Passphrase": PLANTED, "Level": 5 }, "list": [{ "property": "API Key", "value": PLANTED }], "pair": ["token", PLANTED], "pin": 4711, "key": "a8f5f167f44f4964e6c998dee827110c" });
        let r = super::json(&v).to_string();
        assert!(
            !r.contains(PLANTED) && !r.contains("4711") && !r.contains("a8f5"),
            "{r}"
        );
        assert!(r.contains("\"Level\":5") && r.contains("\"id\":7"));
        assert_eq!(
            super::json(&json!({ "key": "cmd:ON", "name": "Den" })),
            json!({ "key": "cmd:ON", "name": "Den" })
        );
    }
    #[test]
    fn a_line_that_is_cleaned_twice_stays_the_same() {
        for s in ["PARTITION_DISARM UserCode=7531 InterfaceID=Composer", "{\"disarm\":true,\"user_code\":\"7531\"}", "password = hunter2-Zebra, next"] {
            let once = text(s);
            assert!(once.contains(HIDDEN) && !once.contains("7531") && !once.contains("Zebra"), "{once}");
            assert_eq!(text(&text(&once)), once);
        }
    }
}
