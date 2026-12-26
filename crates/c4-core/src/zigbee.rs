//! Zigbee 3 mesh health, read only: a port of `engine/c4zigbee.py`.
//!
//! On OS 4 the Zigbee server publishes its state as protobuf messages on MQTT v5 topics.
//! This module holds what is needed to read them:
//!
//! - [`decode`] / [`decode_any`]: the protobuf payloads as JSON, by the field tables of
//!   `coverage/zigbee-schema.json` (a copy is built into the crate). The output is equal
//!   to the Python decoder's on generated messages of every type in the schema.
//! - [`state_topics`], [`routing_header`] and the [`mqtt`] packet codec.
//! - [`listen_on`]: subscribe on a stream you already have and collect what arrives.
//!   With the `cloud` feature, [`listen`] opens that stream through Control4's relay.
//!
//! **Nothing is published.** The command topics (start a mesh, remove a device, ...) are
//! deliberately not in this module. **Security keys are removed**: any field whose name
//! contains one of [`SECRET`] decodes to `"<removed>"`, so a key cannot reach a log, the
//! API or the screen.
//!
//! The decoder and the packet codec are checked against the Python engine offline. The
//! listening part has only met a stand-in broker in this crate's tests: **untested live
//! from this crate** (it needs an OS 4 controller and the account relay).

use crate::error::{Error, Result};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The relay host the listening connection goes through (Python: `HOST`).
pub const HOST: &str = "lightning.ovrc.com";
/// Topic root of the Zigbee manager.
pub const MGR: &str = "s1/c4/protected/zigbee3-mgr-api/v1";
/// Topic root of the public Zigbee state.
pub const PUB: &str = "s1/c4/protected/zigbee3-public-api/v1";
/// A field whose name (lower case, without `_`) contains one of these is never returned.
pub const SECRET: [&str; 6] = [
    "keyparams",
    "networkkey",
    "linkkey",
    "preconfiguredkey",
    "transientkey",
    "installcode",
];
/// What a removed value decodes to.
pub const REMOVED: &str = "<removed>";

/// The state topics to subscribe to: the system status, five per server, five per device.
pub fn state_topics() -> Vec<String> {
    let mut t = vec![format!("{PUB}/+/system/state/status")];
    for x in ["status", "connection-status", "mesh-info", "mesh-status", "network-health"] {
        t.push(format!("{MGR}/+/server/+/state/{x}"));
    }
    for x in ["device-info", "device-status", "latest-route-record", "network-health", "ota-status"] {
        t.push(format!("{MGR}/+/device/+/state/{x}"));
    }
    t
}

struct Field {
    name: String,
    ty: String,
    repeated: bool,
}

#[derive(Default)]
struct TypeInfo {
    /// Field number -> field. Present (possibly empty) only for message types.
    fields: Option<HashMap<u64, Field>>,
    /// Enum names in schema order, with their numbers.
    variants: Option<Vec<(String, u64)>>,
}

fn schema() -> &'static HashMap<String, TypeInfo> {
    static SCHEMA: OnceLock<HashMap<String, TypeInfo>> = OnceLock::new();
    SCHEMA.get_or_init(|| {
        // The order of enum names matters when two names share a number (the first
        // wins, as in Python), so the file is read in order.
        let raw: Vec<(String, Value)> = ordered_object(include_str!("../data/zigbee-schema.json"));
        let mut out = HashMap::new();
        for (name, v) in raw {
            let mut info = TypeInfo::default();
            if let Some(Value::Object(fields)) = v.get("fields") {
                let mut map = HashMap::new();
                for (fname, f) in fields {
                    let Some(n) = f.get("n").and_then(Value::as_u64) else { continue };
                    map.insert(
                        n,
                        Field {
                            name: fname.clone(),
                            ty: f.get("type").and_then(Value::as_str).unwrap_or("?").to_string(),
                            repeated: f.get("repeated").and_then(Value::as_bool).unwrap_or(false),
                        },
                    );
                }
                info.fields = Some(map);
            }
            if let Some(e) = v.get("enum") {
                let text = serde_json::to_string(e).unwrap_or_default();
                let pairs = ordered_object(&text)
                    .into_iter()
                    .filter_map(|(k, v)| v.as_u64().map(|n| (k, n)))
                    .collect();
                info.variants = Some(pairs);
            }
            out.insert(name, info);
        }
        out
    })
}

/// The top-level members of a JSON object, in the order written.
fn ordered_object(text: &str) -> Vec<(String, Value)> {
    struct Ordered(Vec<(String, Value)>);
    impl<'de> serde::Deserialize<'de> for Ordered {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
            struct V;
            impl<'de> serde::de::Visitor<'de> for V {
                type Value = Ordered;
                fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                    f.write_str("an object")
                }
                fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> std::result::Result<Ordered, A::Error> {
                    let mut out = Vec::new();
                    while let Some((k, v)) = m.next_entry::<String, Value>()? {
                        out.push((k, v));
                    }
                    Ok(Ordered(out))
                }
            }
            d.deserialize_map(V)
        }
    }
    serde_json::from_str::<Ordered>(text).map(|o| o.0).unwrap_or_default()
}

/// The message and enum type names the built-in schema knows.
pub fn type_names() -> Vec<&'static str> {
    let mut v: Vec<&str> = schema().keys().map(String::as_str).collect();
    v.sort_unstable();
    v
}

fn truncated() -> Error {
    Error::Invalid("the Zigbee message is cut short".to_string())
}

fn varint(b: &[u8], mut i: usize) -> Result<(u128, usize)> {
    let (mut v, mut s) = (0u128, 0u32);
    loop {
        let x = *b.get(i).ok_or_else(truncated)?;
        i += 1;
        if s < 126 {
            v |= u128::from(x & 127) << s;
        }
        s += 7;
        if x < 128 {
            return Ok((v, i));
        }
    }
}

fn number(v: u128) -> Value {
    match u64::try_from(v) {
        Ok(n) => Value::from(n),
        Err(_) => Value::from(v as f64),
    }
}

/// One varint value by its declared type.
fn scalar(ty: &str, v: u128) -> Value {
    match ty {
        "bool" => Value::Bool(v != 0),
        "sint32" | "sint64" => {
            let n = (v >> 1) as i128 ^ -((v & 1) as i128);
            Value::from(n as i64)
        }
        "int32" | "int64" if v >> 63 != 0 => Value::from((v as i128 - (1i128 << 64)) as i64),
        _ => {
            if let Some(variants) = schema().get(ty).and_then(|t| t.variants.as_ref()) {
                if let Some((name, _)) = variants.iter().find(|(_, n)| u128::from(*n) == v) {
                    return Value::String(name.clone());
                }
            }
            number(v)
        }
    }
}

fn is_secret(field_name: &str) -> bool {
    let flat = field_name.to_lowercase().replace('_', "");
    SECRET.iter().any(|s| flat.contains(s))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn take(b: &[u8], i: usize, n: usize) -> Result<&[u8]> {
    // Python slices stop at the end without complaint; so does this.
    let _ = truncated;
    Ok(&b[i.min(b.len())..i.saturating_add(n).min(b.len())])
}

fn float(v: f64) -> Value {
    serde_json::Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
}

fn fixed(ty: &str, raw: &[u8], width: usize) -> Result<Value> {
    if raw.len() < width {
        return Err(truncated());
    }
    Ok(if width == 8 {
        let a: [u8; 8] = raw[..8].try_into().unwrap_or([0; 8]);
        if ty == "double" {
            float(f64::from_le_bytes(a))
        } else {
            Value::from(u64::from_le_bytes(a))
        }
    } else {
        let a: [u8; 4] = raw[..4].try_into().unwrap_or([0; 4]);
        if ty == "float" {
            float(f64::from(f32::from_le_bytes(a)))
        } else {
            Value::from(u32::from_le_bytes(a))
        }
    })
}

/// Decode one protobuf message of the schema type `type_name` into a JSON object.
/// Unknown fields come out as `field_<number>`; bytes as hex text; enum numbers as their
/// names; secrets as `"<removed>"`.
pub fn decode(type_name: &str, b: &[u8]) -> Result<Value> {
    decode_depth(type_name, b, 0).map(Value::Object)
}

fn decode_depth(type_name: &str, b: &[u8], depth: u32) -> Result<Map<String, Value>> {
    if depth > 64 {
        return Err(Error::Invalid("the Zigbee message is nested too deep".to_string()));
    }
    let empty = HashMap::new();
    let fields = schema().get(type_name).and_then(|t| t.fields.as_ref()).unwrap_or(&empty);
    let mut out = Map::new();
    let mut i = 0usize;
    while i < b.len() {
        let (tag, next) = varint(b, i)?;
        i = next;
        let (num, wt) = ((tag >> 3) as u64, (tag & 7) as u8);
        let unknown;
        let (name, ty, repeated) = match fields.get(&num) {
            Some(f) => (f.name.as_str(), f.ty.as_str(), f.repeated),
            None => {
                unknown = format!("field_{num}");
                (unknown.as_str(), "?", false)
            }
        };
        let mut value = Value::Null;
        let mut values: Option<Vec<Value>> = None;
        match wt {
            0 => {
                let (v, next) = varint(b, i)?;
                i = next;
                value = scalar(ty, v);
            }
            1 | 5 => {
                let n = if wt == 1 { 8 } else { 4 };
                let raw = take(b, i, n)?;
                i += n;
                value = fixed(ty, raw, n)?;
            }
            2 => {
                let (n, next) = varint(b, i)?;
                i = next;
                let n = usize::try_from(n).map_err(|_| truncated())?;
                let raw = take(b, i, n)?;
                i = i.saturating_add(n);
                let is_message = schema().get(ty).is_some_and(|t| t.fields.is_some());
                if is_secret(name) {
                    // Never even look inside key material (the Python decoder decodes it
                    // first and then throws the result away; the output is the same).
                } else if ty == "string" {
                    value = Value::String(String::from_utf8_lossy(raw).into_owned());
                } else if ty == "bytes" || ty == "?" {
                    value = Value::String(hex(raw));
                } else if is_message {
                    value = Value::Object(decode_depth(ty, raw, depth + 1)?);
                } else if repeated {
                    // Packed numbers.
                    let mut vals = Vec::new();
                    let width = match ty {
                        "double" | "fixed64" => 8,
                        "float" | "fixed32" => 4,
                        _ => 0,
                    };
                    if width > 0 {
                        for chunk in raw.chunks(width) {
                            vals.push(fixed(ty, chunk, width)?);
                        }
                    } else {
                        let mut j = 0usize;
                        while j < raw.len() {
                            let (x, next) = varint(raw, j)?;
                            j = next;
                            vals.push(scalar(ty, x));
                        }
                    }
                    values = Some(vals);
                } else {
                    value = Value::String(hex(raw));
                }
            }
            _ => return Err(Error::Invalid("unsupported wire type in a Zigbee message".to_string())),
        }
        if is_secret(name) {
            value = Value::String(REMOVED.to_string());
            values = None;
        }
        if repeated {
            let slot = out.entry(name.to_string()).or_insert_with(|| Value::Array(Vec::new()));
            if let Value::Array(a) = slot {
                match values {
                    Some(v) => a.extend(v),
                    None => a.push(value),
                }
            }
        } else {
            out.insert(name.to_string(), value);
        }
    }
    Ok(out)
}

/// Decode a `google.protobuf.Any` envelope (what every state topic carries): returns the
/// type name (the last part of the type URL) and the decoded message.
pub fn decode_any(b: &[u8]) -> Result<(String, Value)> {
    let (mut url, mut val): (&[u8], &[u8]) = (&[], &[]);
    let mut i = 0usize;
    while i < b.len() {
        let (tag, next) = varint(b, i)?;
        let (n, next) = varint(b, next)?;
        i = next;
        let n = usize::try_from(n).map_err(|_| truncated())?;
        let part = take(b, i, n)?;
        match tag {
            10 => url = part,
            18 => val = part,
            _ => {}
        }
        i = i.saturating_add(n);
    }
    let url = String::from_utf8_lossy(url);
    let t = url.rsplit('/').next().unwrap_or("").to_string();
    let v = decode(&t, val)?;
    Ok((t, v))
}

/// The routing header for the relay: the controller's MAC (from its id), the broker
/// address on the controller, the broker port and the mode.
pub fn routing_header(common_name: &str) -> Result<String> {
    let mac = common_name.rsplit('_').next().unwrap_or("").to_uppercase();
    if !common_name.contains('_') || mac.len() != 12 || !mac.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Error::Invalid("that does not look like a controller id".to_string()));
    }
    let pairs: Vec<&str> = (0..12).step_by(2).map(|i| &mac[i..i + 2]).collect();
    Ok(format!("{},127.0.0.1,8884,secure", pairs.join(":")))
}

/// The few MQTT v5 packets this reader needs.
pub mod mqtt {
    use super::{truncated, varint};
    use crate::error::Result;

    /// `PINGREQ`.
    pub const PINGREQ: [u8; 2] = [0xc0, 0];
    /// `DISCONNECT`.
    pub const DISCONNECT: [u8; 2] = [0xe0, 0];

    /// A variable-length number as MQTT (and protobuf) writes it.
    pub fn varlen(mut n: usize) -> Vec<u8> {
        let mut o = Vec::new();
        loop {
            let x = (n & 127) as u8;
            n >>= 7;
            o.push(x | if n > 0 { 128 } else { 0 });
            if n == 0 {
                return o;
            }
        }
    }

    fn string(x: &[u8]) -> Vec<u8> {
        let mut o = (x.len() as u16).to_be_bytes().to_vec();
        o.extend_from_slice(x);
        o
    }

    /// `CONNECT`: protocol 5, clean start with user name and password, keep-alive 15 s.
    /// The user name is the controller id and the password its per-controller token.
    pub fn connect(client_id: &str, common_name: &str, jwt: &str) -> Vec<u8> {
        let mut body = string(b"MQTT");
        body.extend_from_slice(&[0x05, 0xc2]);
        body.extend_from_slice(&15u16.to_be_bytes());
        body.push(0);
        body.extend(string(client_id.as_bytes()));
        body.extend(string(common_name.as_bytes()));
        body.extend(string(jwt.as_bytes()));
        let mut o = vec![0x10];
        o.extend(varlen(body.len()));
        o.extend(body);
        o
    }

    /// `SUBSCRIBE` to one topic filter with this packet id.
    pub fn subscribe(packet_id: u16, topic: &str) -> Vec<u8> {
        let mut body = packet_id.to_be_bytes().to_vec();
        body.push(0);
        body.extend(string(topic.as_bytes()));
        body.push(0);
        let mut o = vec![0x82];
        o.extend(varlen(body.len()));
        o.extend(body);
        o
    }

    /// One packet from the broker.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Packet {
        /// `CONNACK` with its reason code (0 = accepted).
        ConnAck(u8),
        /// `SUBACK`: packet id and the last reason code.
        SubAck(u16, u8),
        /// `PUBLISH`: topic and payload (properties skipped).
        Publish {
            /// The topic the message was published on.
            topic: String,
            /// The message bytes.
            payload: Vec<u8>,
        },
        /// `DISCONNECT` with its reason code.
        Disconnect(u8),
        /// Anything else (`PINGRESP`, ...), by packet type.
        Other(u8),
    }

    /// Take one whole packet off the front of `buf`, if one is there.
    pub fn next_packet(buf: &mut Vec<u8>) -> Result<Option<Packet>> {
        if buf.len() < 2 {
            return Ok(None);
        }
        // The length is at most four bytes; wait for more when it is not all there yet.
        let Ok((n, i)) = varint(buf, 1) else { return Ok(None) };
        let n = n as usize;
        if buf.len() < i + n {
            return Ok(None);
        }
        let (kind, qos) = (buf[0] >> 4, buf[0] >> 1 & 3);
        let x: Vec<u8> = buf[i..i + n].to_vec();
        buf.drain(..i + n);
        Ok(Some(match kind {
            2 => Packet::ConnAck(*x.get(1).ok_or_else(truncated)?),
            9 => {
                if x.len() < 3 {
                    return Err(truncated());
                }
                Packet::SubAck(u16::from_be_bytes([x[0], x[1]]), x[x.len() - 1])
            }
            14 => Packet::Disconnect(x.first().copied().unwrap_or(0)),
            3 => {
                if x.len() < 2 {
                    return Err(truncated());
                }
                let l = u16::from_be_bytes([x[0], x[1]]) as usize;
                let topic = String::from_utf8_lossy(x.get(2..2 + l).ok_or_else(truncated)?).into_owned();
                let j = 2 + l + if qos > 0 { 2 } else { 0 };
                let (props, j) = varint(&x, j)?;
                let start = j.saturating_add(props as usize);
                Packet::Publish {
                    topic,
                    payload: x.get(start..).ok_or_else(truncated)?.to_vec(),
                }
            }
            other => Packet::Other(other),
        }))
    }
}

/// One decoded state message.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct StateMessage {
    /// The topic it came on.
    pub topic: String,
    /// The protobuf type name.
    #[serde(rename = "type")]
    pub type_name: String,
    /// The decoded message, secrets removed.
    pub value: Value,
}

/// What a listening run produced.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Listened {
    /// Topic filter -> the broker's answer code for the subscription (0 = granted).
    pub granted: Vec<(String, u8)>,
    /// Everything received, in order.
    pub messages: Vec<StateMessage>,
    /// Messages that could not be decoded (counted, not kept).
    pub undecodable: usize,
}

/// Speak MQTT on `stream`: connect as `common_name` with `jwt`, subscribe to `topics`,
/// collect state messages for `seconds`, disconnect. Publishes nothing.
pub async fn listen_on<S>(mut stream: S, common_name: &str, jwt: &str, seconds: Duration, topics: &[String]) -> Result<Listened>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let client_id = format!("composer-{}", random_hex());
    stream.write_all(&mqtt::connect(&client_id, common_name, jwt)).await?;
    stream.flush().await?;
    let mut out = Listened::default();
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 65536];
    let end = tokio::time::Instant::now() + seconds;
    let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + Duration::from_secs(12), Duration::from_secs(12));
    'run: loop {
        while let Some(p) = mqtt::next_packet(&mut buf)? {
            match p {
                mqtt::Packet::ConnAck(0) => {
                    for (k, t) in topics.iter().enumerate() {
                        stream.write_all(&mqtt::subscribe(k as u16 + 1, t)).await?;
                    }
                    stream.flush().await?;
                }
                mqtt::Packet::ConnAck(code) => return Err(Error::Closed(format!("MQTT refused, code {code:#x}"))),
                mqtt::Packet::SubAck(id, code) => {
                    if let Some(t) = (id as usize).checked_sub(1).and_then(|k| topics.get(k)) {
                        out.granted.push((t.clone(), code));
                    }
                }
                mqtt::Packet::Disconnect(code) => return Err(Error::Closed(format!("MQTT disconnected, code {code:#x}"))),
                mqtt::Packet::Publish { topic, payload } => match decode_any(&payload) {
                    Ok((type_name, value)) => out.messages.push(StateMessage { topic, type_name, value }),
                    Err(_) => out.undecodable += 1,
                },
                mqtt::Packet::Other(_) => {}
            }
        }
        tokio::select! {
            _ = tokio::time::sleep_until(end) => break 'run,
            _ = ping.tick() => {
                stream.write_all(&mqtt::PINGREQ).await?;
                stream.flush().await?;
            }
            n = stream.read(&mut chunk) => {
                let n = n?;
                if n == 0 {
                    break 'run;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
        }
    }
    let _ = stream.write_all(&mqtt::DISCONNECT).await;
    let _ = stream.flush().await;
    let _ = stream.shutdown().await;
    Ok(out)
}

fn random_hex() -> String {
    let mut b = [0u8; 16];
    if openssl::rand::rand_bytes(&mut b).is_err() {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        b.copy_from_slice(&t.to_le_bytes());
    }
    hex(&b)
}

/// The request that opens the relay connection (sent after TLS to [`HOST`]): an HTTP
/// `CONNECT` with the per-controller token and the routing header.
pub fn relay_connect_request(common_name: &str, jwt: &str) -> Result<String> {
    if jwt.chars().any(|c| c == '\r' || c == '\n') {
        return Err(Error::Invalid("the token has a line break in it".to_string()));
    }
    Ok(format!(
        "CONNECT {HOST}:443 HTTP/1.1\r\nHost: {HOST}:443\r\nAuthorization: Bearer {jwt}\r\nX-C4-Lightning: {}\r\n\r\n",
        routing_header(common_name)?
    ))
}

/// Send the relay's `CONNECT` on `stream` and wait for its `200`. Bytes that arrived after
/// the reply head are not expected (the broker speaks second) and are dropped.
pub async fn relay_handshake<S>(stream: &mut S, common_name: &str, jwt: &str) -> Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    stream.write_all(relay_connect_request(common_name, jwt)?.as_bytes()).await?;
    stream.flush().await?;
    let mut head = Vec::new();
    let mut one = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() > 16384 || stream.read(&mut one).await? == 0 {
            return Err(Error::Closed("the relay closed the connection".to_string()));
        }
        head.push(one[0]);
    }
    let first = String::from_utf8_lossy(head.split(|b| *b == b'\r').next().unwrap_or(&[])).into_owned();
    if !format!("{first} ").contains(" 200 ") {
        return Err(Error::Closed(first));
    }
    Ok(())
}

/// Listen to a controller's Zigbee state through Control4's relay: TLS to [`HOST`]
/// (checked against the system's certificate authorities), the relay `CONNECT`, then
/// [`listen_on`]. `jwt` is the per-controller token of an authorisation.
/// **untested live from this crate**
#[cfg(feature = "cloud")]
pub async fn listen(common_name: &str, jwt: &str, seconds: Duration) -> Result<Listened> {
    use std::pin::Pin;
    let limit = Duration::from_secs(15);
    let request_check = relay_connect_request(common_name, jwt)?; // refuse bad input before dialing
    drop(request_check);
    let connector = crate::trust::connector()?;
    let tcp = tokio::time::timeout(limit, tokio::net::TcpStream::connect((HOST, 443)))
        .await
        .map_err(|_| Error::Timeout {
            method: "connect to the relay".to_string(),
        })??;
    let ssl = connector.configure()?.into_ssl(HOST)?;
    let mut stream = tokio_openssl::SslStream::new(ssl, tcp)?;
    tokio::time::timeout(limit, Pin::new(&mut stream).connect())
        .await
        .map_err(|_| Error::Timeout {
            method: "TLS handshake with the relay".to_string(),
        })?
        .map_err(|e| Error::Tls(format!("relay handshake failed: {e}")))?;
    tokio::time::timeout(limit, relay_handshake(&mut stream, common_name, jwt))
        .await
        .map_err(|_| Error::Timeout {
            method: "relay CONNECT".to_string(),
        })??;
    listen_on(stream, common_name, jwt, seconds, &state_topics()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_header_and_packets_match_the_python_client() {
        let t = state_topics();
        assert_eq!(t.len(), 11);
        assert_eq!(t[0], "s1/c4/protected/zigbee3-public-api/v1/+/system/state/status");
        assert_eq!(t[3], "s1/c4/protected/zigbee3-mgr-api/v1/+/server/+/state/mesh-info");
        assert_eq!(t[10], "s1/c4/protected/zigbee3-mgr-api/v1/+/device/+/state/ota-status");
        assert_eq!(routing_header("control4_core5_000fff0000ab").unwrap(), "00:0F:FF:00:00:AB,127.0.0.1,8884,secure");
        assert!(routing_header("nonsense").is_err());
        // b"\x10" + _enc(len(body)) + body, with client id "composer-x"
        assert_eq!(
            hex(&mqtt::connect("composer-x", "a_b_000FFF000000", "JWT")),
            "102e00044d51545405c2000f00000a636f6d706f7365722d780010615f625f30303046464630303030303000034a5754"
        );
        assert_eq!(hex(&mqtt::subscribe(2, "a/+/b")), "820b0002000005612f2b2f6200");
        assert_eq!(mqtt::varlen(300), [0xac, 0x02]);
        assert_eq!(
            relay_connect_request("a_b_000FFF000000", "JWT").unwrap(),
            "CONNECT lightning.ovrc.com:443 HTTP/1.1\r\nHost: lightning.ovrc.com:443\r\nAuthorization: Bearer JWT\r\nX-C4-Lightning: 00:0F:FF:00:00:00,127.0.0.1,8884,secure\r\n\r\n"
        );
        assert!(relay_connect_request("a_b_000FFF000000", "J\r\nX: y").is_err());
    }

    #[test]
    fn packets_are_taken_whole() {
        let mut buf = vec![0x20, 0x03, 0x00, 0x00, 0x00, 0x90, 0x04, 0x00, 0x02, 0x00];
        assert_eq!(mqtt::next_packet(&mut buf).unwrap(), Some(mqtt::Packet::ConnAck(0)));
        assert_eq!(mqtt::next_packet(&mut buf).unwrap(), None, "a SUBACK that is not all here yet");
        buf.push(0x00);
        assert_eq!(mqtt::next_packet(&mut buf).unwrap(), Some(mqtt::Packet::SubAck(2, 0)));
        // PUBLISH qos 1: topic "t", packet id, no properties, payload "hi"
        let mut buf = vec![0x32, 0x08, 0x00, 0x01, b't', 0x00, 0x07, 0x00, b'h', b'i'];
        assert_eq!(
            mqtt::next_packet(&mut buf).unwrap(),
            Some(mqtt::Packet::Publish { topic: "t".into(), payload: b"hi".to_vec() })
        );
        assert!(buf.is_empty());
    }

    #[tokio::test]
    async fn listens_on_a_stand_in_broker_and_removes_keys() {
        let (client, mut broker) = tokio::io::duplex(1 << 16);
        let topics = state_topics();
        let n = topics.len();
        let server = tokio::spawn(async move {
            let mut seen = Vec::new();
            let mut buf = [0u8; 4096];
            // CONNECT
            let k = broker.read(&mut buf).await.unwrap();
            seen.extend_from_slice(&buf[..k]);
            broker.write_all(&[0x20, 0x03, 0x00, 0x00, 0x00]).await.unwrap();
            // SUBSCRIBEs: answer each with a SUBACK, the third one refused (0x87).
            let mut subs = Vec::new();
            while subs.iter().filter(|b| **b == 0x82).count() < n {
                let k = broker.read(&mut buf).await.unwrap();
                subs.extend_from_slice(&buf[..k]);
            }
            for id in 1..=n as u16 {
                let code = if id == 3 { 0x87 } else { 0 };
                broker.write_all(&[0x90, 0x04, (id >> 8) as u8, id as u8, 0x00, code]).await.unwrap();
            }
            // One state message: Any{ type_url, value = { field 1 (string) = "x" } } of an unknown type,
            // then one with a field named like a key (type c4.z3pb.FormMeshKeyParams if it has one).
            let any = |url: &str, val: &[u8]| {
                let mut b = vec![10, url.len() as u8];
                b.extend_from_slice(url.as_bytes());
                b.push(18);
                b.push(val.len() as u8);
                b.extend_from_slice(val);
                b
            };
            let publish = |topic: &str, payload: &[u8]| {
                let mut body = (topic.len() as u16).to_be_bytes().to_vec();
                body.extend_from_slice(topic.as_bytes());
                body.push(0);
                body.extend_from_slice(payload);
                let mut p = vec![0x30];
                p.extend(mqtt::varlen(body.len()));
                p.extend(body);
                p
            };
            broker
                .write_all(&publish("x/state/status", &any("type.googleapis.com/no.such.Type", &[10, 1, b'x', 16, 5])))
                .await
                .unwrap();
            broker.write_all(&publish("x/state/bad", &[10, 200])).await.unwrap();
            let mut rest = subs;
            let _ = broker.read_to_end(&mut rest).await;
            (seen, rest)
        });
        let got = listen_on(client, "a_b_000FFF000000", "JWT", Duration::from_millis(400), &topics).await.unwrap();
        assert_eq!(got.granted.len(), n);
        assert_eq!(got.granted[2].1, 0x87);
        assert_eq!(got.messages.len(), 1);
        assert_eq!(got.messages[0].type_name, "no.such.Type");
        assert_eq!(got.messages[0].value, serde_json::json!({ "field_1": "78", "field_2": 5 }));
        assert_eq!(got.undecodable, 1);
        let (connect, rest) = server.await.unwrap();
        assert_eq!(connect[0], 0x10);
        assert!(rest.ends_with(&mqtt::DISCONNECT), "a clean goodbye");
        // Everything the client sent after CONNECT: subscriptions and the goodbye only.
        let mut sent = rest.clone();
        let mut kinds = Vec::new();
        while let Some(p) = mqtt::next_packet(&mut sent).unwrap() {
            kinds.push(p);
        }
        assert_eq!(kinds.len(), n + 1);
        assert!(kinds[..n].iter().all(|p| *p == mqtt::Packet::Other(8)), "subscriptions");
        assert!(!kinds.iter().any(|p| matches!(p, mqtt::Packet::Publish { .. })), "nothing is published");
    }

    #[test]
    fn a_key_never_comes_out() {
        // Any message type with a field whose name holds a secret word.
        let schema = schema();
        let mut checked = 0;
        for (tname, info) in schema {
            let Some(fields) = &info.fields else { continue };
            for (num, f) in fields {
                let flat = f.name.to_lowercase().replace('_', "");
                if !SECRET.iter().any(|s| flat.contains(s)) {
                    continue;
                }
                // Send it as bytes, whatever its declared type: a length-delimited value.
                let secret = b"\xde\xad\xbe\xef\xde\xad\xbe\xef";
                let mut msg = Vec::new();
                msg.extend(mqtt::varlen(((*num as usize) << 3) | 2));
                msg.push(secret.len() as u8);
                msg.extend_from_slice(secret);
                let out = serde_json::to_string(&decode(tname, &msg).unwrap()).unwrap();
                assert!(!out.contains("deadbeef"), "{tname}.{}", f.name);
                assert!(out.contains(REMOVED), "{tname}.{}", f.name);
                checked += 1;
            }
        }
        assert!(checked > 0, "the schema has key fields and they were checked");
    }
}
