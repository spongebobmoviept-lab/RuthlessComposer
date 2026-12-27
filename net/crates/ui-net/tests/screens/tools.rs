//! The small tools: power outlets, fixed addresses, switch ports, phone sign-in and the others.
use crate::house::{COMMUNITY, PASSWORD, Start, USER};
use crate::{Look, house};
use area::{AreaError, json};
use egui::Key;
use egui::accesskit::Role;

fn open(tool: &str) -> Look { let mut l = Look::new(Start::default()); l.see("Front Gate"); l.page("Tools"); l.press(tool); l }
fn sign_in(l: &mut Look, password: &str) { l.write("User name", USER); l.write("Password", password); l.press("Sign in") }

// ------------------------------------------------------------- power outlets

fn outlets() -> Look { let mut l = open("Power outlets"); l.see("Sign in to the WattBox"); sign_in(&mut l, PASSWORD); l.see("Rack WattBox"); l }

#[test]
fn outlets_need_a_sign_in() {
    let mut l = open("Power outlets");
    // The one of the list is read without a click. That changes nothing on it.
    assert_eq!(l.last("outlets"), json!({ "address": "10.77.0.60" }));
    l.see("Sign in to the WattBox");
    assert!(l.find("Sign in")[0].off && l.find("User name")[0].value.is_empty(), "nothing is guessed");
    sign_in(&mut l, "not-the-word");
    l.until("it says why", |l| l.painted().iter().any(|p| p.text.contains("did not accept")));
    assert_eq!(l.last("outlet_sign_in"), json!({ "address": "10.77.0.60", "user": USER, "password": "not-the-word", "remember": false }));
    l.press("Remember it on this computer");
    sign_in(&mut l, PASSWORD);
    l.see("It is kept until the program closes, because this computer has no keychain that answers");
    for t in ["Rack WattBox", "WB-800VPS-IPVM-8", "319 W", "battery 96 %, lasts 24 min", "Network switch", "31.2 W", "Outlet 8", "Read just now"] { l.see(t) }
}

#[test]
fn restart_an_outlet() {
    let mut l = outlets();
    l.press_nth("Restart...", 1);
    l.see("Restart Network switch?");
    l.press("Cancel");
    l.not("Restart Network switch?");
    assert_eq!(l.times("outlet_set"), 0, "nothing happens without the answer");
    l.press_nth("Restart...", 1);
    l.press("Restart");
    assert_eq!(l.last("outlet_set"), json!({ "address": "10.77.0.60", "outlet": 2, "do": "restart", "confirm": true }));
    l.see("Network switch is restarting");
    l.see("Restarting");
}

#[test]
fn turn_an_outlet_off_and_on() {
    let mut l = outlets();
    // Outlet 5. Turning off stands behind the menu: it is rarely what is wanted.
    l.press_nth("more", 4);
    l.press("Turn off...");
    l.see("Turn Amplifier off?");
    l.see("stays off until somebody turns it on");
    l.press("Turn off");
    assert_eq!(l.last("outlet_set"), json!({ "address": "10.77.0.60", "outlet": 5, "do": "off", "confirm": true }));
    l.see("Amplifier is off");
    l.until("two are off now", |l| { l.settle(); l.find("Turn on...").len() == 2 });
    l.press_nth("Turn on...", 0);
    l.see("Turn Amplifier on?");
    l.press("Turn on");
    l.until("one is off now", |l| l.find("Turn on...").len() == 1);
    // One that refuses.
    l.press_nth("more", 2);
    l.press("Turn off...");
    l.press("Turn off");
    l.see("The WattBox did not do it.");
}

#[test]
fn an_outlet_that_does_not_answer() {
    let mut l = open("Power outlets");
    l.write("Address of the WattBox", "10.77.0.2");
    l.key(Key::Enter);
    l.see("10.77.0.2 has no Telnet port open");
    // Back to the one of the list with a click.
    l.press("WattBox");
    l.see("Sign in to the WattBox");
    let mut l = Look::new(Start { scanned: false, ..Default::default() });
    l.page("Tools");
    l.see("Restart what hangs on a WattBox");
    assert_eq!(l.times("outlets"), 0);
    assert!(l.find("Read")[0].off);
}

// ------------------------------------------------------------- fixed addresses

fn leases() -> Look { let mut l = open("Fixed addresses"); l.press("RouterOS"); l.see("Sign in to the router"); sign_in(&mut l, PASSWORD); l.see("Example hEX 7.16"); l }

#[test]
fn a_router_that_cannot_be_read() {
    let mut l = open("Fixed addresses");
    // The one on the way to the internet comes first.
    assert_eq!(l.last("leases"), json!({ "router": "10.77.0.1", "plain": false }));
    l.see("This program can read and write reservations only on a MikroTik router");
    l.press("Open its web page");
    assert_eq!(l.opened, ["http://10.77.0.1/"]);
    l.write("Address of the router", "10.77.0.99");
    l.press("Read");
    l.see("No web page answers at 10.77.0.99");
}

#[test]
fn give_a_device_its_address() {
    let mut l = leases();
    l.see("In use, 9 min left");
    l.see("Old camera");
    l.pick("Family Room Roku");
    l.press("Always give it 10.77.0.32");
    assert_eq!(l.last("lease_fix"), json!({ "router": "10.77.0.4", "mac": "10:59:32:10:00:32", "address": "10.77.0.32", "name": "Family Room Roku", "plain": false }));
    l.see("Family Room Roku always gets 10.77.0.32 from now on");
    l.see("Take the reservation away...");
    l.undo();
    assert_eq!(l.last("lease_free"), json!({ "router": "10.77.0.4", "id": "*2", "confirm": true, "plain": false }));
    // The question before one goes.
    l.pick("Controller");
    l.press("Take the reservation away...");
    l.see("Take the reservation away?");
    l.see("may get another address than 10.77.0.10");
    l.press("Cancel");
    l.press("Take the reservation away...");
    l.press("Take it away");
    assert_eq!(l.last("lease_free")["id"], "*1");
    l.see("The reservation for Controller is gone");
}

#[test]
fn from_the_device_list() {
    let mut l = Look::new(Start::default());
    l.see("Front Gate");
    l.choose("RACK-PC", "Always give it this address...");
    l.see("Address of the router");
    l.see("3C:52:82:10:00:40");
    l.press("Copy the MAC address");
    assert_eq!(l.copied, ["3C:52:82:10:00:40"]);
    l.press("RouterOS");
    sign_in(&mut l, PASSWORD);
    l.press("Always give it 10.77.0.40");
    assert_eq!(l.last("lease_fix")["name"], "RACK-PC");
    l.until("the card is gone", |l| l.find("Not this one").is_empty());
    // And the other way out of it.
    l.page("Devices");
    l.choose("RACK-PC", "Always give it this address...");
    l.press("Not this one");
    l.not("3C:52:82:10:00:40   ");
    assert!(l.find("Not this one").is_empty());
}

#[test]
fn a_router_without_encryption() {
    let mut l = open("Fixed addresses");
    l.write("Address of the router", "10.77.0.2");
    l.press("Read");
    l.see("Send the password readable?");
    l.press("Cancel");
    l.press("Read");
    l.press("Use it");
    assert_eq!(l.last("leases"), json!({ "router": "10.77.0.2", "plain": true }));
    l.see("Sign in to the router");
    sign_in(&mut l, "not-the-word");
    assert_eq!(l.last("router_sign_in")["plain"], true);
    // Another router is asked with encryption first again.
    l.write("Address of the router", "10.77.0.4");
    l.press("Read");
    assert_eq!(l.last("leases"), json!({ "router": "10.77.0.4", "plain": false }));
}

// ------------------------------------------------------------- switch and phone

#[test]
fn ports_of_a_switch() {
    let mut l = open("Switch ports");
    assert_eq!(l.find("Address of the switch")[0].value, "10.77.0.2", "the switch of the list");
    assert!(l.find("Read the ports")[0].off, "no word is guessed");
    l.write("Community word", "public-or-not");
    l.press("Read the ports");
    l.see("SNMP does not say which");
    l.write("Community word", COMMUNITY);
    l.press("Read the ports");
    l.see("Port 3 only runs at 100 Mb.");
    l.see("No link");
    l.see("1 Gb");
}

#[test]
fn a_phone_signs_in() {
    let mut l = open("Phone sign-in");
    assert!(l.find("Test the sign-in")[0].off);
    l.write("Server", "10.77.0.61");
    l.write("User name", "spare");
    l.write("Password", "not-the-word");
    l.press("Test the sign-in");
    l.see("The user name or the password is wrong.");
    assert!(l.find("Test a call, too").is_empty());
    l.write("Password", PASSWORD);
    l.key(Key::Enter);
    l.see("User name and password are accepted.");
    l.press("Test a call, too");
    l.see("Nothing rang.");
    // When a phone is signed in with this name the call could ring there: it is not offered.
    l.write("User name", "door");
    l.press("Test the sign-in");
    l.see("1 device is signed in with this name now.");
    assert!(l.find("Test a call, too").is_empty());
    // An own port, over TCP.
    l.write("Server", "10.77.0.61:5080");
    l.press("TCP");
    l.press("Test the sign-in");
    let a = l.last("sip_test");
    assert_eq!((a["server"].as_str(), a["port"].as_i64(), a["transport"].as_str()), (Some("10.77.0.61"), Some(5080), Some("tcp")));
}

// ------------------------------------------------------------- the others

#[test]
fn makers_and_waking() {
    let mut l = open("MAC and wake");
    l.write("MAC address or name of a maker", "000fff010203");
    l.see("Control4");
    l.press("Copy MAC address");
    assert_eq!(l.copied, ["00:0F:FF:01:02:03"]);
    l.press("Wake it");
    assert_eq!(l.last("wake"), json!({ "mac": "00:0F:FF:01:02:03" }));
    l.see("Sent. A computer needs up to a minute");
    l.write("MAC address or name of a maker", "sonos");
    l.see("Sonos");
    l.write("MAC address or name of a maker", "no such maker anywhere");
    l.see("No maker has this in its name.");
    // This computer does not have to be woken.
    l.see("Wake one of these");
    assert!(!l.has("laptop"));
    let n = l.find("Wake").len();
    assert!(n >= 3);
    l.press_nth("Wake", 0);
    assert_eq!(l.times("wake"), 2);
}

#[test]
fn a_subnet() {
    let mut l = open("Subnet");
    l.see("10.77.0.0/24");
    l.write("192.168.1.20/24 or 192.168.1.20 255.255.255.0", "192.168.1.20 255.255.254.0");
    for t in ["192.168.0.0/23", "192.168.0.1", "192.168.1.254", "192.168.1.255", "510", "192.168.2.0/23"] { l.see(t) }
    l.press("Copy Network");
    assert_eq!(l.copied, ["192.168.0.0/23"]);
    l.write("192.168.1.20/24 or 192.168.1.20 255.255.255.0", "not one");
    l.not("192.168.0.0/23");
}

#[test]
fn a_web_request() {
    let mut l = open("Web request");
    assert!(l.find("Send")[0].off);
    l.write("http://192.168.1.20/", "https://10.77.0.42/");
    l.key(Key::Enter);
    assert_eq!(l.last("web_request"), json!({ "url": "https://10.77.0.42/", "method": "GET" }));
    for t in ["200", "70 bytes from 10.77.0.42:443", "The certificate is not trusted", "Content-Type", "DiskStation"] { l.see(t) }
    l.take("Method", "POST");
    let field = l.things().into_iter().find(|t| t.role == Role::MultilineTextInput).unwrap();
    l.hit(&field, egui::PointerButton::Primary);
    l.types("{}");
    l.press("Send");
    assert_eq!(l.last("web_request"), json!({ "url": "https://10.77.0.42/", "method": "POST", "body": "{}" }));
}

#[test]
fn a_web_request_that_fails() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "web_request", |_| Err(AreaError::new(502, "closed", "10.77.0.42 refuses connections on port 80."))));
    l.page("Tools");
    l.press("Web request");
    l.write("http://192.168.1.20/", "10.77.0.42");
    l.press("Send");
    l.see("refuses connections on port 80");
}

#[test]
fn snmp() {
    let mut l = open("SNMP");
    l.write("Address", "10.77.0.2");
    assert!(l.find("Ask")[0].off);
    l.write("Community word", COMMUNITY);
    l.write("Under (1.3.6.1.2.1.1)", "1.3.6.1.2.1.1");
    l.press("Ask");
    assert_eq!(l.last("snmp_walk"), json!({ "address": "10.77.0.2", "community_secret": COMMUNITY, "root": "1.3.6.1.2.1.1" }));
    l.see("Rack Switch 24 PoE example firmware 1.2");
    // The numbers that everybody has are named, and a time is a time: 16909060 hundredths of a second.
    for t in ["What it is", "Running for", "46 h", "Name"] { l.see(t) }
    l.not("16909060");
}

#[test]
fn listen() {
    let mut l = open("Listen");
    l.see("Hear what a device sends");
    assert!(l.find("Listen").iter().any(|t| t.role == Role::Button && t.off), "a port is needed");
    l.write("Port", "0");
    assert!(l.find("Listen").iter().any(|t| t.role == Role::Button && t.off));
    l.press("UDP");
    l.write("Port", "9999");
    l.key(Key::Enter);
    assert_eq!(l.last("listen"), json!({ "kind": "udp", "port": 9999 }));
    l.see("UDP port 9999");
    l.see("link down");
    l.see("02 ff 00 41 03");
    // Something new came in: it is read at once.
    let n = l.times("services");
    l.tell("net.heard", json!({ "id": 1 }));
    assert!(l.times("services") > n);
    l.press("Syslog");
    assert_eq!(l.last("listen"), json!({ "kind": "udp", "port": 5514 }));
    l.see("UDP port 5514");
    l.press_nth("Stop", 0);
    l.not("UDP port 9999");
    l.press("Stop");
    l.see("Hear what a device sends");
}

#[test]
fn a_port_that_is_taken() {
    let mut l = Look::with(Start::default(), |r| r.on("net", "listen", |_| Err(AreaError::conflict("Another program uses port 514 already."))));
    l.page("Tools");
    l.press("Listen");
    l.write("Port", "514");
    l.key(Key::Enter);
    l.see("Another program uses port 514 already.");
}

#[test]
fn share_a_folder() {
    let mut l = open("Share a folder");
    assert!(l.find("Share")[0].off);
    l.see("Everybody on the network can read the folder until you stop it.");
    l.write("Folder, or drop one here", "/no/such/folder");
    l.press("Share");
    l.see("This folder is not there.");
    let dir = l.dir.display().to_string();
    l.drop_file(&dir);
    assert_eq!(l.find("Folder, or drop one here")[0].value, dir);
    l.press("Share");
    assert_eq!(l.last("share_folder"), json!({ "kind": "web", "folder": dir }));
    l.see("http://10.77.0.50:8099/");
    l.press("Copy");
    assert_eq!(l.copied, ["http://10.77.0.50:8099/"]);
    l.press("TFTP");
    l.press("Share");
    assert_eq!(l.last("share_folder")["kind"], "tftp");
    l.until("two are shared", |l| l.find("Stop").len() == 2);
    l.press_nth("Stop", 0);
    l.press("Stop");
    l.until("nothing is shared", |l| l.find("Stop").is_empty());
    let _ = house::now();
}

/// Kept on an earlier day, and of no use now: the page says why, and there is a place to type the new one.
#[test]
fn a_kept_sign_in_that_is_refused() {
    let no = |ip: &'static str| move |_: &area::Value| Err(AreaError::new(401, "sign_in_again", format!("{ip} does not accept the kept user name and password any more. Type the new ones.")));
    let mut l = Look::with(Start::default(), |r| r.on("net", "outlets", no("10.77.0.60")).on("net", "leases", no("10.77.0.1")));
    l.see("Front Gate");
    l.page("Tools");
    l.press("Power outlets");
    l.see("Sign in to the WattBox");
    l.see("10.77.0.60 does not accept the kept user name and password any more.");
    l.press("Fixed addresses");
    l.see("Sign in to the router");
    l.see("10.77.0.1 does not accept the kept user name and password any more.");
}

/// Two devices that hand out addresses: which, what they say, and that this is wrong.
#[test]
fn address_servers() {
    let mut l = open("Address servers");
    l.see("Who hands out addresses?");
    l.press("Look for address servers");
    l.see("More than one device hands out addresses here");
    l.see("Example Gateway");
    l.see("10.77.0.209");
    // Where the system does not let it ask, it says so, and what it did in place of that.
    let mut l = Look::with(Start::default(), |r| r.on("net", "dhcp_check", |_| Ok(json!({ "asked": false, "looked": 21, "silent": 6, "servers": [{ "address": "10.77.0.1", "how": "lease", "name": "Example Gateway", "offers": "10.77.0.50", "mask": "255.255.255.0", "router": "10.77.0.1", "dns": ["10.77.0.1"], "lease": 86400 }, { "address": "10.77.0.30", "how": "listens", "name": "Kitchen", "kind": "speaker" }] }))));
    l.command("net.dhcp");
    l.press("Look for address servers");
    l.see("Only one address server was found");
    l.see("Of 21 devices in the list, 6 do not say");
    l.see("only for their own wireless parts: Kitchen (10.77.0.30)");
}

/// Every tool says what it is for, when one needs it, an example, and what one gets.
#[test]
fn every_tool_explains_itself() {
    let mut l = Look::new(Start { scanned: false, ..Default::default() });
    for (id, title) in [("net.outlets", "Restart what hangs on a WattBox"), ("net.leases", "Give a device always the same address"), ("net.dhcp", "Who hands out addresses?"), ("net.ports", "Which ports have a link, and how fast?"), ("net.web", "See the whole answer of a device"), ("net.snmp", "What a device says about itself"), ("net.listen", "Hear what a device sends"), ("net.share", "Give a file to a device")] {
        l.command(id);
        l.see(title);
        for part in ["When you need it", "Example", "What you get"] { l.see(part) }
    }
    // Where there is a form at once, the same stands behind one line.
    for (id, title) in [("net.unifi", "UniFi"), ("net.sip", "Phone sign-in"), ("net.mac", "Who made it?"), ("net.subnet", "Subnet"), ("net.own_ports", "Ports in use on this computer")] {
        l.command(id);
        l.press(&format!("What {title} is for"));
        for part in ["When you need it", "Example", "What you get"] { l.see(part) }
    }
}

#[test]
fn ports_in_use_on_this_computer() {
    let mut l = open("Ports in use");
    l.see("Taken by iperf3");
    l.see("cupsd");
    l.see("only for this computer itself");
    l.press("Port Checker");
    assert!(l.t.world().sent.contains(&area::Msg::Other { to: "tools", what: "open", data: json!("tools.ports") }));
    l.write("Search port or program", "631");
    l.not("iperf3");
    l.press("Ports of a switch");
    l.see("Which ports have a link, and how fast?");
}
