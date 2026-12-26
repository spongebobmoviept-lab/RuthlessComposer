//! What answers on a device, in plain words. One table for the ports and one for what devices
//! announce; the scan, the list, the export and the screens all read from here.
use crate::device::Device;
use serde::{Deserialize, Serialize};

/// How a service can be opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Open {
    #[default]
    None,
    Web,
    Ssh,
    Telnet,
    Video,
}

/// One thing that answers on a device.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Service {
    /// The group it is filtered by: one of [`GROUPS`], or empty.
    pub group: String,
    /// "Secure web page".
    pub name: String,
    /// Nothing when it was only announced.
    pub port: Option<u16>,
    /// What the device itself said there: the title of its page, its greeting.
    pub says: String,
    pub open: Open,
    /// The address of its page.
    pub url: String,
}

/// Group, its name on a button, and its short name in the list.
pub const GROUPS: &[(&str, &str, &str)] = &[
    ("control4", "Control4", "Control4"),
    ("web", "Web page", "Web"),
    ("ssh", "SSH", "SSH"),
    ("telnet", "Telnet", "Telnet"),
    ("video", "Video stream", "Video"),
    ("files", "File sharing", "Files"),
    ("print", "Printing", "Printing"),
    ("airplay", "AirPlay", "AirPlay"),
    ("cast", "Cast", "Cast"),
    ("music", "Music", "Music"),
    ("remote", "Remote desktop", "Remote"),
    ("home", "Smart home", "Smart home"),
    ("phone", "Telephone (SIP)", "SIP"),
    ("dns", "Name server (DNS)", "DNS"),
    ("snmp", "SNMP", "SNMP"),
];
pub fn group_name(g: &str) -> &'static str {
    GROUPS.iter().find(|x| x.0 == g).map_or("Other", |x| x.1)
}
pub fn group_short(g: &str) -> &'static str {
    GROUPS.iter().find(|x| x.0 == g).map_or("Other", |x| x.2)
}

/// A port, its name, its group, how it opens.
type Port = (u16, &'static str, &'static str, Open);
/// Ports of an ordinary scan.
pub const PORTS: &[Port] = &[
    (21, "File transfer (FTP)", "files", Open::None),
    (22, "SSH", "ssh", Open::Ssh),
    (23, "Telnet", "telnet", Open::Telnet),
    (53, "Name server (DNS)", "dns", Open::None),
    (80, "Web page", "web", Open::Web),
    (139, "File sharing (old Windows)", "files", Open::None),
    (443, "Secure web page", "web", Open::Web),
    (445, "File sharing", "files", Open::None),
    (554, "Video stream", "video", Open::Video),
    (631, "Printing", "print", Open::None),
    (1400, "Sonos", "music", Open::None),
    (3389, "Remote desktop", "remote", Open::None),
    (4998, "IR and relay box", "", Open::None),
    (5000, "Port 5000", "", Open::None),
    (5020, "Control4 Director", "control4", Open::None),
    (5021, "Control4 Director (secure)", "control4", Open::None),
    (5060, "Telephone (SIP)", "phone", Open::None),
    (5900, "Screen sharing", "remote", Open::None),
    (7000, "AirPlay", "airplay", Open::None),
    (8000, "Port 8000", "", Open::None),
    (8008, "Cast", "cast", Open::None),
    (8060, "Roku", "", Open::None),
    (8080, "Web page", "web", Open::Web),
    (8443, "Secure web page", "web", Open::Web),
    (9100, "Printing", "print", Open::None),
];
/// What a deep scan asks besides.
pub const MORE: &[Port] = &[
    (25, "Mail", "", Open::None),
    (81, "Web page", "web", Open::Web),
    (88, "Web page", "web", Open::Web),
    (110, "Mail", "", Open::None),
    (111, "Shared services (RPC)", "", Open::None),
    (143, "Mail", "", Open::None),
    (389, "Directory", "", Open::None),
    (548, "File sharing (Apple)", "files", Open::None),
    (873, "File copy (rsync)", "files", Open::None),
    (902, "VMware", "", Open::None),
    (1723, "VPN", "", Open::None),
    (1883, "Smart home (MQTT)", "home", Open::None),
    (1935, "Video (RTMP)", "video", Open::None),
    (2000, "Port 2000", "", Open::None),
    (2049, "File sharing (NFS)", "files", Open::None),
    (2323, "Telnet", "telnet", Open::Telnet),
    (3000, "Web page", "web", Open::Web),
    (3306, "Database", "", Open::None),
    (4999, "Serial box", "", Open::None),
    (5001, "Secure web page", "web", Open::Web),
    (5061, "Telephone (SIP, secure)", "phone", Open::None),
    (5555, "Android remote control", "", Open::None),
    (6466, "Android TV", "", Open::None),
    (6668, "Tuya", "home", Open::None),
    (7547, "Internet provider access", "", Open::None),
    (8001, "Samsung TV", "", Open::None),
    (8002, "Samsung TV (secure)", "", Open::None),
    (8009, "Cast (secure)", "cast", Open::None),
    (8081, "Web page", "web", Open::Web),
    (8088, "Web page", "web", Open::Web),
    (8123, "Home Assistant", "home", Open::Web),
    (8200, "Media server", "", Open::None),
    (8291, "MikroTik", "", Open::None),
    (8554, "Video stream", "video", Open::Video),
    (8728, "MikroTik", "", Open::None),
    (8883, "Smart home (MQTT, secure)", "home", Open::None),
    (8888, "Web page", "web", Open::Web),
    (9000, "Web page", "web", Open::Web),
    (9090, "Web page", "web", Open::Web),
    (9443, "Secure web page", "web", Open::Web),
    (10000, "Web page", "web", Open::Web),
    (32400, "Plex", "", Open::Web),
    (34567, "Camera", "video", Open::None),
    (37777, "Dahua camera", "video", Open::None),
    (49152, "UPnP", "", Open::None),
    (62078, "iPhone or iPad", "", Open::None),
];
/// Ports that speak TLS from the first letter.
const SECURE: &[u16] = &[443, 5001, 8443, 9443];
pub fn secure(p: u16) -> bool {
    SECURE.contains(&p)
}

fn known(p: u16) -> Option<&'static Port> {
    PORTS.iter().chain(MORE).find(|x| x.0 == p)
}
pub fn port_name(p: u16) -> &'static str {
    known(p).map_or("", |x| x.1)
}
/// Ports that never have a web page: reading them would only disturb.
pub fn never_web(p: u16) -> bool {
    known(p).is_some_and(|x| x.3 != Open::Web && !matches!(p, 5000 | 8000 | 8008 | 8060 | 8200 | 1400 | 2000 | 49152))
}

/// How devices announce a service (Bonjour), what that is, and its group.
const ANNOUNCED: &[(&str, &str, &str)] = &[
    ("_http._tcp", "Web page", "web"),
    ("_https._tcp", "Secure web page", "web"),
    ("_ssh._tcp", "SSH", "ssh"),
    ("_telnet._tcp", "Telnet", "telnet"),
    ("_rtsp._tcp", "Video stream", "video"),
    ("_axis-video._tcp", "Video stream", "video"),
    ("_airplay._tcp", "AirPlay", "airplay"),
    ("_raop._tcp", "AirPlay", "airplay"),
    ("_googlecast._tcp", "Cast", "cast"),
    ("_sonos._tcp", "Sonos", "music"),
    ("_spotify-connect._tcp", "Spotify", "music"),
    ("_ipp._tcp", "Printing", "print"),
    ("_ipps._tcp", "Printing", "print"),
    ("_printer._tcp", "Printing", "print"),
    ("_pdl-datastream._tcp", "Printing", "print"),
    ("_scanner._tcp", "Scanner", "print"),
    ("_uscan._tcp", "Scanner", "print"),
    ("_smb._tcp", "File sharing", "files"),
    ("_afpovertcp._tcp", "File sharing (Apple)", "files"),
    ("_nfs._tcp", "File sharing (NFS)", "files"),
    ("_sftp-ssh._tcp", "SSH", "ssh"),
    ("_rfb._tcp", "Screen sharing", "remote"),
    ("_hap._tcp", "Apple Home (HomeKit)", "home"),
    ("_matter._tcp", "Matter", "home"),
    ("_hue._tcp", "Hue bridge", "home"),
    ("_home-assistant._tcp", "Home Assistant", "home"),
    ("_lutron._tcp", "Lutron", "home"),
    ("_leap._tcp", "Lutron", "home"),
    ("_mqtt._tcp", "Smart home (MQTT)", "home"),
    ("_androidtvremote2._tcp", "Android TV", ""),
    ("SNMP", "SNMP", "snmp"),
];
/// The plain name of an announced service, or nothing.
pub fn announced(service: &str) -> Option<&'static str> {
    ANNOUNCED.iter().find(|a| a.0 == service).map(|a| a.1)
}

/// This text is the name of an announced service, and nothing that a device said.
pub fn announced_name(says: &str) -> bool {
    ANNOUNCED.iter().any(|a| a.1 == says)
}

/// Everything that answers on it: from its open ports, and from what it announces.
pub fn of(d: &Device) -> Vec<Service> {
    let mut out: Vec<Service> = vec![];
    for (p, says) in &d.ports {
        let mut s = Service { port: Some(*p), says: says.clone(), ..Default::default() };
        let named = |s: &mut Service, name: &str, group: &str| (s.name, s.group) = (name.into(), group.into());
        if let Some((_, name, group, open)) = known(*p) {
            named(&mut s, name, group);
            s.open = *open;
        } else if let Some((_, name, group)) = ANNOUNCED.iter().find(|a| a.1 == says) {
            // The device said itself what is on this port.
            named(&mut s, name, group);
            (s.says, s.open) = (String::new(), match *group { "ssh" => Open::Ssh, "telnet" => Open::Telnet, "video" => Open::Video, "web" => Open::Web, _ => Open::None });
        } else {
            named(&mut s, &format!("Port {p}"), "");
        }
        if *p == 5000 && d.services.iter().any(|x| x.starts_with("_airplay") || x.starts_with("_raop")) {
            named(&mut s, "AirPlay", "airplay");
        }
        if *p == 8000 && d.heard_by("hikvision") {
            named(&mut s, "Hikvision", "video");
        }
        // Recorders use these for something else. A player that casts has no video port.
        if matches!(p, 8008 | 8009) && !d.services.contains("_googlecast._tcp") && (d.onvif || d.heard_by("hikvision") || d.ports.contains_key(&554)) {
            named(&mut s, &format!("Port {p}"), "");
        }
        let page = d.pages.get(p);
        if let Some(g) = page {
            s.open = Open::Web;
            s.says = if g.title.is_empty() { s.says } else { g.title.clone() };
            // What it is says more than "Web page"; only where nothing is known, that is the name.
            if s.group == "web" || s.group.is_empty() && (s.name.starts_with("Port ") || matches!(p, 5000 | 8000 | 49152)) {
                named(&mut s, if g.tls { "Secure web page" } else { "Web page" }, "web");
            }
        }
        if s.open == Open::Web {
            let tls = page.map_or(secure(*p), |g| g.tls);
            let usual = *p == if tls { 443 } else { 80 };
            s.url = format!("{}://{}{}/", if tls { "https" } else { "http" }, d.ip, if usual { String::new() } else { format!(":{p}") });
        }
        if s.says == s.name {
            s.says.clear();
        }
        out.push(s);
    }
    for (_, name, group) in ANNOUNCED.iter().filter(|a| d.services.contains(a.0)) {
        // Its port has the same name already, or belongs to the same thing.
        if !out.iter().any(|s| s.name == *name || !group.is_empty() && s.group == *group && !matches!(*group, "home" | "music")) {
            out.push(Service { name: name.to_string(), group: group.to_string(), ..Default::default() });
        }
    }
    if d.heard_by("sddp") && !out.iter().any(|s| s.group == "control4") {
        out.push(Service { name: "Announces itself to Control4".into(), group: "control4".into(), ..Default::default() });
    }
    if d.onvif && !out.iter().any(|s| s.group == "video") {
        out.push(Service { name: "Camera (ONVIF)".into(), group: "video".into(), ..Default::default() });
    }
    out
}

/// "Web, SSH, AirPlay": each group once, the ones a dealer looks for first.
pub fn short(all: &[Service]) -> Vec<String> {
    let mut out: Vec<String> = GROUPS.iter().filter(|g| all.iter().any(|s| s.group == g.0)).map(|g| g.2.to_string()).collect();
    for s in all.iter().filter(|s| s.group.is_empty()) {
        // A number says little in a list; the details have it.
        if !s.name.starts_with("Port ") && !out.contains(&s.name) {
            out.push(s.name.clone());
        }
    }
    out
}
/// "Web page (80), SSH (22)", for a file.
pub fn long(all: &[Service]) -> String {
    all.iter().map(|s| s.port.map_or(s.name.clone(), |p| if s.name.starts_with("Port ") { s.name.clone() } else { format!("{} ({p})", s.name) })).collect::<Vec<_>>().join(", ")
}
/// What a person may type to find it, besides its name.
pub fn words(s: &Service) -> &'static str {
    match s.group.as_str() {
        "web" => "web page http https",
        "ssh" => "ssh terminal",
        "video" => "video stream rtsp camera onvif",
        "files" => "file sharing smb ftp nfs",
        "print" => "printing printer",
        "cast" => "cast chromecast",
        "remote" => "remote desktop rdp vnc",
        "phone" => "sip telephone",
        "home" => "smart home",
        "control4" => "control4 director",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Page;
    use std::collections::BTreeSet;

    fn dev(ports: &[(u16, &str)], services: &[&str]) -> Device {
        Device { ip: "192.0.2.9".into(), ports: ports.iter().map(|(p, s)| (*p, s.to_string())).collect(), services: services.iter().map(|s| s.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn every_port_has_one_name_and_a_known_group() {
        let mut seen = BTreeSet::new();
        for (p, name, group, _) in PORTS.iter().chain(MORE) {
            assert!(seen.insert(p) && !name.is_empty(), "{p}");
            assert!(group.is_empty() || GROUPS.iter().any(|g| g.0 == *group), "{p}: {group}");
        }
        assert!(ANNOUNCED.iter().all(|a| a.2.is_empty() || GROUPS.iter().any(|g| g.0 == a.2)));
    }

    #[test]
    fn plain_words_and_what_opens() {
        let mut d = dev(&[(22, "SSH-2.0-Example"), (80, "Example/1.0"), (554, ""), (8443, ""), (8123, ""), (40123, "")], &[]);
        d.pages.insert(8443, Page { tls: true, title: "Settings".into() });
        d.pages.insert(40123, Page { tls: false, title: String::new() });
        let all = of(&d);
        let says: Vec<_> = all.iter().map(|s| (s.name.as_str(), s.open, s.url.as_str())).collect();
        assert_eq!(says, [("SSH", Open::Ssh, ""), ("Web page", Open::Web, "http://192.0.2.9/"), ("Video stream", Open::Video, ""), ("Home Assistant", Open::Web, "http://192.0.2.9:8123/"), ("Secure web page", Open::Web, "https://192.0.2.9:8443/"), ("Web page", Open::Web, "http://192.0.2.9:40123/")]);
        assert_eq!(all[4].says, "Settings");
        assert_eq!(short(&all), ["Web", "SSH", "Video", "Smart home"]);
        assert_eq!(long(&all[..2]), "SSH (22), Web page (80)");
    }

    #[test]
    fn what_is_announced_counts_once() {
        let all = of(&dev(&[(7000, ""), (41000, "Spotify"), (6000, "")], &["_airplay._tcp", "_raop._tcp", "_spotify-connect._tcp", "_hap._tcp", "_unknown._tcp"]));
        let names: Vec<_> = all.iter().map(|s| (s.name.as_str(), s.port)).collect();
        assert_eq!(names, [("Port 6000", Some(6000)), ("AirPlay", Some(7000)), ("Spotify", Some(41000)), ("Apple Home (HomeKit)", None)]);
        assert_eq!(short(&all), ["AirPlay", "Music", "Smart home"]);
        // Port 5000 of an AirPlay speaker is AirPlay, of others it is not known.
        assert_eq!(of(&dev(&[(5000, "")], &["_raop._tcp"]))[0].name, "AirPlay");
        assert_eq!(of(&dev(&[(5000, "")], &[]))[0].group, "");
        // Port 8009 casts on a player, and not on a recorder.
        assert_eq!(short(&of(&dev(&[(8009, "")], &[]))), ["Cast"]);
        assert_eq!(short(&of(&dev(&[(554, ""), (8009, "")], &[]))), ["Video"]);
    }
}
