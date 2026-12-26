//! What the Director says about connections, decoded from the raw replies.
//!
//! The decoders here read the same elements as `c4_core::decode::bindings`, plus the ones
//! that helper leaves out and that Composer shows: the exclude groups (a shared port that
//! is in use by another one), `flags` and `binding_info`.
//!
//! Shapes as the lab controller sends them (read live):
//! `binding { type, name, deviceid, bindingid, provider, isbound, binding_info, flags,
//! bindingclasses { bindingclass { class, rank, autobind, excludeids { excludeid } } },
//! boundconsumers { bound { deviceid, bindingid, name, boundclasses { boundclass } } },
//! boundprovider { bound { .. } } }`,
//! `networkbinding { deviceid, networkbindingid, addresstype, addr, uuid, ssdptype, status }`
//! and `<connection name type address firmware gateway port state deviceid bindingid/>`.
//! An `excludeid` is the name of a group ("Serial1X"): points of one device that name the
//! same group share one physical port, so only one of them can be in use.

use c4_ctx::c4_core::Element;
use c4_ctx::Value;

/// Connection type numbers (`<binding><type>`).
///
/// Read live on the lab and compared with what real Composer shows for the same rows:
/// 1 is "Control", 5 "Video", 6 "Audio", 7 "RoomControl", and 2 is the link between a
/// driver and its own proxy, which Composer does not list. Other numbers are valid for the
/// Director (the lab has one type 3 point) but nothing here claims to know their name.
pub mod kind {
    /// Control (serial, IR, relay, contact, button link, ...).
    pub const CONTROL: i64 = 1;
    /// The link between a driver and its own proxy. Composer hides these.
    pub const PROXY: i64 = 2;
    /// Video.
    pub const VIDEO: i64 = 5;
    /// Audio.
    pub const AUDIO: i64 = 6;
    /// A room's own choices: video end-point, audio end-point, volume, ...
    pub const ROOM: i64 = 7;
}

/// The words Composer puts in the "Type" column.
pub fn type_label(t: i64) -> String {
    match t {
        kind::CONTROL => "Control".to_string(),
        kind::PROXY => "Driver link".to_string(),
        kind::VIDEO => "Video".to_string(),
        kind::AUDIO => "Audio".to_string(),
        kind::ROOM => "RoomControl".to_string(),
        other => format!("Type {other}"),
    }
}

/// One class a connection point offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Class {
    /// For example `HDMI`, `RS_232`, `BUTTON_LINK`, `VIDEO_SELECTION`.
    pub class: String,
    /// Rank given by the driver.
    pub rank: i64,
    /// The Director connects this class by itself when it can.
    pub autobind: bool,
}

/// The other end of a made connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    /// Device (or room) at the other end.
    pub device_id: i64,
    /// Its connection point.
    pub binding_id: i64,
    /// Name of that connection point.
    pub name: String,
    /// Classes the connection is made with.
    pub classes: Vec<String>,
}

/// One connection point of a device or room (`<binding>`).
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// Device (or room) it belongs to.
    pub device_id: i64,
    /// Id of the point on that device.
    pub binding_id: i64,
    /// Name shown in Connections.
    pub name: String,
    /// Type number, see [`kind`].
    pub btype: i64,
    /// True for an output (provider), false for an input (consumer).
    pub provider: bool,
    /// True when something is connected.
    pub is_bound: bool,
    /// Classes it offers.
    pub classes: Vec<Class>,
    /// What it is connected to.
    pub bound: Vec<End>,
    /// Exclude groups: points of the same device that name the same group share one port.
    pub exclude: Vec<String>,
    /// `flags`, as sent.
    pub flags: Option<String>,
    /// `binding_info`, as sent (JSON view of the element), when it carries anything.
    pub info: Option<Value>,
}

fn text(e: &Element, name: &str) -> String {
    e.child_text(name).unwrap_or("").trim().to_string()
}

fn int(e: &Element, name: &str) -> Option<i64> {
    e.child_text(name).and_then(|t| t.trim().parse().ok())
}

/// The Director writes booleans as `1`/`0` and as `True`/`False`.
pub fn truthy(t: &str) -> bool {
    matches!(t.trim(), "1" | "True" | "true" | "TRUE")
}

fn end(b: &Element) -> End {
    End {
        device_id: int(b, "deviceid").unwrap_or(0),
        binding_id: int(b, "bindingid").unwrap_or(0),
        name: text(b, "name"),
        classes: b
            .iter("boundclass")
            .map(|c| c.text.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect(),
    }
}

fn point(b: &Element, default_device: Option<i64>) -> Point {
    let mut bound: Vec<End> = Vec::new();
    if let Some(c) = b.child("boundconsumers") {
        bound.extend(c.children_named("bound").map(end));
    }
    if let Some(p) = b.child("boundprovider") {
        if p.child("deviceid").is_some() {
            bound.push(end(p));
        } else {
            bound.extend(p.children_named("bound").map(end));
        }
    }
    bound.retain(|e| e.device_id != 0);
    let info = b
        .child("binding_info")
        .filter(|i| !i.children.is_empty() || !i.attrs.is_empty() || !i.text.trim().is_empty())
        .map(Element::to_json);
    Point {
        device_id: int(b, "deviceid").or(default_device).unwrap_or(0),
        binding_id: int(b, "bindingid").unwrap_or(0),
        name: text(b, "name"),
        btype: int(b, "type").unwrap_or(0),
        provider: truthy(b.child_text("provider").unwrap_or("0")),
        is_bound: truthy(b.child_text("isbound").unwrap_or("0")) || !bound.is_empty(),
        classes: b
            .child("bindingclasses")
            .map(|cs| {
                cs.children_named("bindingclass")
                    .map(|c| Class {
                        class: text(c, "class"),
                        rank: int(c, "rank").unwrap_or(0),
                        autobind: truthy(c.child_text("autobind").unwrap_or("0")),
                    })
                    .filter(|c| !c.class.is_empty())
                    .collect()
            })
            .unwrap_or_default(),
        bound,
        exclude: {
            let mut groups: Vec<String> = Vec::new();
            // Per class on the lab; directly under the binding is accepted too.
            for x in b.iter("excludeid") {
                let g = x.text.trim();
                if !g.is_empty() && !groups.iter().any(|h| h == g) {
                    groups.push(g.to_string());
                }
            }
            groups
        },
        flags: b
            .child_text("flags")
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_string),
        info,
    }
}

/// Every connection point in a `GetBindings*` reply. `default_device` fills the device id
/// when a per-device reply leaves it out.
pub fn points(root: &Element, default_device: Option<i64>) -> Vec<Point> {
    root.iter("binding").map(|b| point(b, default_device)).collect()
}

impl Point {
    /// The classes both points offer, in this point's order.
    pub fn shared_classes<'a>(&'a self, other: &'a Point) -> impl Iterator<Item = &'a str> + 'a {
        self.classes
            .iter()
            .map(|c| c.class.as_str())
            .filter(move |c| other.classes.iter().any(|o| o.class == *c))
    }

    /// True when the two points are on the same device and share a physical port.
    pub fn shares_port_with(&self, other: &Point) -> bool {
        self.device_id == other.device_id
            && self.binding_id != other.binding_id
            && self.exclude.iter().any(|g| other.exclude.contains(g))
    }

    /// True when this point is connected to that device and point.
    pub fn is_bound_to(&self, device_id: i64, binding_id: i64) -> bool {
        self.bound
            .iter()
            .any(|e| e.device_id == device_id && e.binding_id == binding_id)
    }

    /// "Output" for a provider, "Input" for a consumer, as Composer writes it.
    pub fn direction(&self) -> &'static str {
        if self.provider {
            "Output"
        } else {
            "Input"
        }
    }

    /// The class names joined for the "Connection" column.
    pub fn class_label(&self) -> String {
        self.classes.iter().map(|c| c.class.as_str()).collect::<Vec<_>>().join(", ")
    }
}

/// Address types of a network address, as `GetNetworkBindings` reports them (measured live
/// by the Python engine: asking for type 1 returns only the discovered (SDDP) entries, 2
/// the IP ones, 3 the ZigBee ones).
pub mod address_type {
    /// Found by discovery; the address is the device's unique id.
    pub const SDDP: i64 = 1;
    /// A typed IP address.
    pub const IP: i64 = 2;
    /// A ZigBee address.
    pub const ZIGBEE: i64 = 3;
    /// A host name. The four below are the numbers of Composer's own client library.
    pub const HOSTNAME: i64 = 4;
    /// An IP address the Director reaches over SSL: the driver decides that.
    pub const SSL: i64 = 5;
    /// A host name the Director reaches over SSL.
    pub const SSL_HOSTNAME: i64 = 6;
    /// A socket inside the controller.
    pub const LOCAL: i64 = 7;
    /// A Z-Wave address.
    pub const ZWAVE: i64 = 8;

    /// What a typed address is, for a device whose entry is of type `now`: Composer's own rule. A device
    /// that is reached over SSL stays so, whatever is typed.
    pub fn typed(now: i64, address: &str) -> i64 {
        let ssl = matches!(now, SSL | SSL_HOSTNAME);
        if matches!(now, ZIGBEE | ZWAVE | LOCAL) {
            now
        } else if address.parse::<std::net::IpAddr>().is_ok() {
            if ssl { SSL } else { IP }
        } else if address.contains(':') {
            SDDP
        } else if ssl {
            SSL_HOSTNAME
        } else {
            HOSTNAME
        }
    }
}

/// The network a network address belongs to, in one word.
pub fn network_kind(address_type: i64) -> &'static str {
    match address_type {
        address_type::SDDP | address_type::IP | address_type::HOSTNAME | address_type::SSL | address_type::SSL_HOSTNAME | address_type::LOCAL => "ip",
        address_type::ZIGBEE => "zigbee",
        address_type::ZWAVE => "zwave",
        _ => "other",
    }
}

/// How an address type reads in the "Address Type" column.
pub fn address_type_label(address_type: i64) -> &'static str {
    c4_ctx::address_type_name(address_type)
}

/// One network address of a device (`<networkbinding>`).
#[derive(Debug, Clone, PartialEq)]
pub struct NetEntry {
    /// The device.
    pub device_id: i64,
    /// Its network connection point.
    pub binding_id: i64,
    /// See [`address_type`].
    pub address_type: i64,
    /// `addr`: the IP or ZigBee address. Empty when none is set.
    pub addr: String,
    /// `uuid`: the unique id of a discovered device. Empty when none.
    pub uuid: String,
    /// `ssdptype`: the discovery type the device answers to.
    pub ssdp_type: String,
    /// `status`, as sent.
    pub status: String,
    /// Any other child element the Director sent, kept so nothing is hidden.
    pub extra: serde_json::Map<String, Value>,
}

impl NetEntry {
    /// The address to show: the IP or ZigBee address, or else the unique id.
    pub fn address(&self) -> &str {
        if self.addr.is_empty() {
            &self.uuid
        } else {
            &self.addr
        }
    }

    /// True when the device has an address.
    pub fn identified(&self) -> bool {
        !self.addr.is_empty() || !self.uuid.is_empty()
    }

    /// `Some(true)` online, `Some(false)` offline, `None` when the Director did not say.
    pub fn online(&self) -> Option<bool> {
        let s = self.status.trim().to_ascii_lowercase();
        match s.as_str() {
            "online" | "1" | "true" | "connected" => Some(true),
            "offline" | "0" | "false" | "disconnected" => Some(false),
            _ => None,
        }
    }
}

const NET_KNOWN: &[&str] = &[
    "deviceid",
    "networkbindingid",
    "addresstype",
    "addr",
    "uuid",
    "ssdptype",
    "status",
];

/// Every `<networkbinding>` of a `GetNetworkBindings*` reply.
pub fn net_entries(root: &Element, default_device: Option<i64>) -> Vec<NetEntry> {
    root.iter("networkbinding")
        .map(|n| {
            let mut extra = serde_json::Map::new();
            for c in &n.children {
                if !NET_KNOWN.contains(&c.name.as_str()) {
                    extra.insert(c.name.clone(), c.to_json());
                }
            }
            NetEntry {
                device_id: int(n, "deviceid").or(default_device).unwrap_or(0),
                binding_id: int(n, "networkbindingid").unwrap_or(0),
                address_type: int(n, "addresstype").unwrap_or(0),
                addr: text(n, "addr"),
                uuid: text(n, "uuid"),
                ssdp_type: text(n, "ssdptype"),
                status: text(n, "status"),
                extra,
            }
        })
        .collect()
}

/// One row of `GetNetworkConnections`: a device's network link as the Director holds it,
/// or (without a device id) a program connected to the Director itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NetConn {
    /// Device, when the link belongs to a project device.
    pub device_id: Option<i64>,
    /// Its network connection point.
    pub binding_id: Option<i64>,
    /// Model name of the device, or "Director" / "Zigbee Server".
    pub name: String,
    /// Address type, see [`address_type`].
    pub address_type: i64,
    /// Address, when there is one.
    pub address: String,
    /// Port, when there is one.
    pub port: Option<i64>,
    /// Firmware version, when the device reported one.
    pub firmware: String,
    /// Gateway, when reported.
    pub gateway: String,
    /// `state`, as sent ("1" on the links that are up on the lab, "0" on the others).
    pub state: String,
}

impl NetConn {
    /// True when the Director says the link is up.
    pub fn up(&self) -> bool {
        self.state.trim() == "1"
    }
}

/// Every `<connection>` of a `GetNetworkConnections*` reply.
pub fn net_conns(root: &Element) -> Vec<NetConn> {
    root.iter("connection")
        .map(|c| {
            let a = |k: &str| c.attr(k).unwrap_or("").trim().to_string();
            NetConn {
                device_id: c.attr("deviceid").and_then(|t| t.trim().parse().ok()),
                binding_id: c.attr("bindingid").and_then(|t| t.trim().parse().ok()),
                name: a("name"),
                address_type: c.attr("type").and_then(|t| t.trim().parse().ok()).unwrap_or(0),
                address: a("address"),
                port: c.attr("port").and_then(|t| t.trim().parse().ok()),
                firmware: a("firmware"),
                gateway: a("gateway"),
                state: a("state"),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<c4soap name="GetBindingsByDevice" result="1"><bindings>
      <binding><type>1</type><name>SERIAL 1</name><deviceid>10</deviceid><bindingid>1</bindingid>
        <provider>True</provider><isbound>False</isbound>
        <bindingclasses><bindingclass><class>RS_232</class><rank>0</rank><autobind>False</autobind>
          <excludeids><excludeid>Serial1X</excludeid></excludeids></bindingclass></bindingclasses>
        <flags>0</flags><binding_info/></binding>
      <binding><type>1</type><name>IR OUT 1</name><deviceid>10</deviceid><bindingid>3</bindingid>
        <provider>1</provider><isbound>1</isbound>
        <bindingclasses><bindingclass><class>IR_OUT</class><rank>0</rank><autobind>0</autobind>
          <excludeids><excludeid>Serial1X</excludeid></excludeids></bindingclass></bindingclasses>
        <boundconsumers><bound><deviceid>20</deviceid><bindingid>2</bindingid><name>IR Sensor</name>
          <boundclasses><boundclass>IR_OUT</boundclass></boundclasses></bound></boundconsumers></binding>
      <binding><type>7</type><name>Video End-Point</name><deviceid>30</deviceid><bindingid>1</bindingid>
        <provider>False</provider><isbound>True</isbound>
        <bindingclasses><bindingclass><class>VIDEO_SELECTION</class><rank>0</rank><autobind>False</autobind></bindingclass></bindingclasses>
        <boundprovider><bound><deviceid>40</deviceid><bindingid>7000</bindingid><name>Room Selection - Output</name>
          <boundclasses><boundclass>VIDEO_SELECTION</boundclass></boundclasses></bound></boundprovider></binding>
      <binding><type>7</type><name>Audio End-Point 1</name><bindingid>2</bindingid>
        <provider>False</provider><isbound>False</isbound>
        <bindingclasses><bindingclass><class>AUDIO_SELECTION</class></bindingclass></bindingclasses>
        <boundprovider/></binding>
    </bindings></c4soap>"#;

    #[test]
    fn decodes_points_with_both_sides() {
        let root = Element::parse(SAMPLE).unwrap();
        let ps = points(&root, Some(99));
        assert_eq!(ps.len(), 4);

        let serial = &ps[0];
        assert_eq!((serial.device_id, serial.binding_id), (10, 1));
        assert!(serial.provider && !serial.is_bound);
        assert_eq!(serial.exclude, vec!["Serial1X".to_string()]);
        assert!(serial.shares_port_with(&ps[1]) && !serial.shares_port_with(&ps[2]));
        assert_eq!(serial.class_label(), "RS_232");
        assert_eq!(serial.direction(), "Output");
        assert_eq!(serial.info, None);

        let ir = &ps[1];
        assert!(ir.is_bound);
        assert_eq!(ir.bound.len(), 1);
        assert!(ir.is_bound_to(20, 2));
        assert_eq!(ir.bound[0].classes, vec!["IR_OUT".to_string()]);

        let room = &ps[2];
        assert_eq!(room.btype, kind::ROOM);
        assert_eq!(type_label(room.btype), "RoomControl");
        assert_eq!(room.direction(), "Input");
        assert!(room.is_bound_to(40, 7000));

        // A per-device reply without <deviceid> takes the id that was asked for, and an
        // empty <boundprovider/> is not a connection.
        let audio = &ps[3];
        assert_eq!(audio.device_id, 99);
        assert!(audio.bound.is_empty() && !audio.is_bound);
    }

    #[test]
    fn shared_classes_follow_the_first_points_order() {
        let mk = |classes: &[&str], provider: bool| Point {
            device_id: 1,
            binding_id: 1,
            name: String::new(),
            btype: kind::VIDEO,
            provider,
            is_bound: false,
            classes: classes
                .iter()
                .map(|c| Class { class: c.to_string(), rank: 0, autobind: false })
                .collect(),
            bound: vec![],
            exclude: vec![],
            flags: None,
            info: None,
        };
        let a = mk(&["HDMI", "COMPONENT", "COMPOSITE"], true);
        let b = mk(&["COMPOSITE", "HDMI"], false);
        assert_eq!(a.shared_classes(&b).collect::<Vec<_>>(), vec!["HDMI", "COMPOSITE"]);
        assert_eq!(a.shared_classes(&mk(&["STEREO"], false)).count(), 0);
    }

    #[test]
    fn decodes_network_entries_and_keeps_unknown_fields() {
        let xml = r#"<c4soap name="GetNetworkBindings" result="1"><networkbindings>
          <networkbinding><deviceid>50</deviceid><networkbindingid>6001</networkbindingid>
            <addresstype>2</addresstype><addr>192.0.2.10</addr><uuid></uuid><ssdptype></ssdptype>
            <status>online</status><port>8080</port></networkbinding>
          <networkbinding><deviceid>51</deviceid><networkbindingid>6001</networkbindingid>
            <addresstype>1</addresstype><addr></addr><uuid>example-uuid</uuid><ssdptype>c4:example</ssdptype>
            <status>offline</status></networkbinding>
          <networkbinding><deviceid>52</deviceid><networkbindingid>6000</networkbindingid>
            <addresstype>3</addresstype><addr>000fff0000000001</addr><status></status></networkbinding>
        </networkbindings></c4soap>"#;
        let root = Element::parse(xml).unwrap();
        let es = net_entries(&root, None);
        assert_eq!(es.len(), 3);
        assert_eq!(es[0].address(), "192.0.2.10");
        assert_eq!(es[0].online(), Some(true));
        assert_eq!(es[0].extra.get("port"), Some(&Value::String("8080".to_string())));
        assert_eq!(network_kind(es[0].address_type), "ip");
        assert_eq!(es[1].address(), "example-uuid");
        assert_eq!(es[1].online(), Some(false));
        assert_eq!(address_type_label(es[1].address_type), "UUID");
        // Composer's rule: what is typed decides, and a device that is reached over SSL stays so.
        use super::address_type as t;
        assert_eq!([(2, "192.0.2.9"), (2, "amp.example.net"), (5, "192.0.2.9"), (5, "amp.example.net"), (1, "192.0.2.9"), (1, "example:01"), (3, "000fff0000000001"), (2, "2001:db8::1")].map(|(now, a)| t::typed(now, a)), [2, 4, 5, 6, 2, 1, 3, 2]);
        assert_eq!([4, 5, 6, 7, 8, 0].map(network_kind), ["ip", "ip", "ip", "ip", "zwave", "other"]);
        assert_eq!(network_kind(es[2].address_type), "zigbee");
        assert_eq!(es[2].online(), None);
        assert!(es[2].identified());
    }

    #[test]
    fn decodes_network_connections_with_and_without_a_device() {
        let xml = r#"<c4soap name="GetNetworkConnections" result="1"><connections>
          <connection name="Example Player" type="2" address="192.0.2.10" firmware="" gateway="" port="8988" state="0" deviceid="50" bindingid="6001"/>
          <connection name="Director" type="2" address="192.0.2.20" firmware="" gateway="" port="45000" state="1"/>
        </connections></c4soap>"#;
        let cs = net_conns(&Element::parse(xml).unwrap());
        assert_eq!(cs.len(), 2);
        assert_eq!((cs[0].device_id, cs[0].binding_id, cs[0].port), (Some(50), Some(6001), Some(8988)));
        assert!(!cs[0].up());
        assert_eq!(cs[1].device_id, None);
        assert!(cs[1].up());
    }

    #[test]
    fn unknown_types_are_not_given_a_made_up_name() {
        assert_eq!(type_label(1), "Control");
        assert_eq!(type_label(7), "RoomControl");
        assert_eq!(type_label(3), "Type 3");
    }
}
