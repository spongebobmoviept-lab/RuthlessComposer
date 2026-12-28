//! Area `net`: the network tools. They work without a controller.
//!
//! One scan finds every device and merges what each source says into one row ([`scan`],
//! [`device`]); [`engine`] keeps the list, the jobs and the saved scans. The rules about what
//! may be scanned stand in [`target`]. No password is ever tried that a person did not type.
//!
//! Live values come as events: `net.devices` (rows that changed, progress), `net.ping`,
//! `net.trace`, `net.term` (a terminal has something new), `net.heard` (a listener),
//! `net.speed` (a running speed test, five times a second), `net.said` (an announcement).
mod announce;
mod arp;
mod camera;
mod control4;
mod device;
mod dhcp;
mod discover;
mod ear;
mod engine;
mod export;
mod files;
mod http;
mod icmp;
mod leases;
mod logins;
mod nets;
#[cfg(unix)]
pub mod outside;
mod ports;
mod project_cam;
mod rtp;
mod rtsp;
mod scan;
pub mod services;
mod sip;
mod snmp;
mod speed;
mod sys;
mod target;
mod terminal;
mod tools;
pub use tools::subnet;
mod unifi;
mod vendor;
pub mod video;
mod watch;
mod wattbox;
mod wifi;

pub use device::Device;
pub use services::port_name;

/// How many addresses a typed range has, or what is wrong with it, without asking anybody.
pub fn range(text: &str) -> Result<usize, String> {
    let ips = target::parse(text).map_err(|e| e.message)?;
    target::check(&ips, &[], true).map_err(|e| e.message)?;
    Ok(ips.len())
}
/// The same for typed ports.
pub fn port_list(text: &str) -> Result<usize, String> {
    ports::parse(text).map(|p| p.len()).map_err(|e| e.message)
}
/// Every network card's IPv4 address on this computer (loopback and unset left out), the default
/// card first. Discovery sends its search out all of them, because a controller may answer on a
/// tunnel or VPN card, not only the card that holds the default route.
pub fn card_ips() -> Vec<std::net::Ipv4Addr> {
    sys::nics()
        .into_iter()
        .map(|n| n.ip)
        .filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
        .collect()
}
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(feature = "testing")]
pub mod unifi_stand_in;
use base64::Engine as _;
use c4_ctx::{AreaError, AreaResult, Args, Ctx, OpInfo, Value, json};
use engine::engine;
use std::net::Ipv4Addr;

pub const KEY: &str = "net";

pub const OPS: &[OpInfo] = &[
    // Scan
    OpInfo::read("networks", "The networks this computer is on, and known: every network there is a sign of (own, routes, heard from devices, in the project, found at the router, added, scanned before), what a scan of each would cover, and whether this computer is on it or the router stands between"),
    OpInfo::read("networks_find", "Look for more networks: asks the own router at the addresses that a router usually has in its other networks. Nothing leaves the house"),
    OpInfo::read("network_add", "Add networks to the list of this job by hand: a range like 192.168.2.0/24, or several").args("{ range: string }"),
    OpInfo::read("network_forget", "Take a network off the list that was added by hand or found at the router").args("{ range: string }"),
    OpInfo::read("scan_start", "Look for every device on the network: ping, neighbours, ports, names and announcements at once. Answers at once; read devices for the result. Without ranges it takes the network to the internet; ranges 'all' takes every known network. Asks for allow_outside for a network that is not known, for instead when a scan is running, and for same_site when the router is not the one of this job. Public addresses are refused")
        .args("{ ranges?: string, mode?: 'ping'|'normal'|'deep', speed?: 'gentle'|'normal'|'fast', allow_outside?: boolean, same_site?: boolean, instead?: boolean }"),
    OpInfo::read("scan_stop", "Stop the scan at once. What was found stays"),
    OpInfo::read("devices", "The device list of the open job with every source, mark (new, changed, gone, unchecked) and address problem, and how the scan is doing. With wait: true it answers when the scan is done")
        .args("{ wait?: boolean }"),
    OpInfo::read("device", "One device by its row number, IP address or MAC address").args("{ id?: number, address?: string }"),
    OpInfo::read("port_check", "Check the ports of one device in the list: the usual ones, more, all 65535, or typed ones like 80, 8000-8100. Answers at once and tells how it goes with the event net.ports; with wait: true it answers when it is done")
        .args("{ address: string, ports?: 'usual'|'more'|'all'|string, wait?: boolean }"),
    OpInfo::read("port_check_stop", "Stop checking ports. What was found stays"),
    OpInfo::read("device_set", "Write down a name, a note or a kind for a device (kept on this computer)")
        .args("{ id: number, name?: string, note?: string, kind?: string }"),
    OpInfo::read("device_forget", "Take a device off the list; it comes back when it is found again").args("{ id: number }"),
    OpInfo::read("jobs", "The jobs on this computer; each has its own device list and saved scans"),
    OpInfo::read("job_open", "Open a job, or start a new one with this name").args("{ name: string }"),
    OpInfo::read("job_delete", "Delete a job with its saved scans from this computer. This cannot be undone").args("{ name: string, confirm: boolean }"),
    OpInfo::read("scans", "The saved scans of the open job, newest first"),
    OpInfo::read("scan_compare", "What is different between two saved scans: new, gone, not asked, changed").args("{ older: number, newer: number }"),
    OpInfo::read("list_set", "Keep a list of addresses to compare with: any text with a name, an IP address and maybe a MAC address on each line, or a file")
        .args("{ text?: string, path?: string }"),
    OpInfo::read("list_check", "Every line of the kept list, or of the given entries, against the scan: same, moved, other, missing, unknown")
        .args("{ entries?: [{ name: string, address: string, mac?: string }] }"),
    OpInfo::read("export", "Write the device list, or a saved scan, to an Excel (xlsx) or CSV file. Without a path it goes to Documents; an older file is never overwritten")
        .args("{ format?: 'xlsx'|'csv', path?: string, scan?: number }"),
    OpInfo::read("project_check", "The network addresses of the open Control4 project against the scan: same, moved (with the address now), other (another device answers there), missing, unknown, none (no address yet), and which found device could be the one. Remembers which device stood behind each address, so that it is found again later. Refuses a job that belongs to another project unless anyway: true")
        .args("{ project: string, entries: [{ name: string, address: string, uuid?: string, model?: string, driver?: string, device_id: number, binding_id: number }], anyway?: boolean }"),
    OpInfo::read("project_accept", "A device was replaced: the one that answers at the address of the project now is the right one").args("{ device_id: number, binding_id: number, address: string }"),
    // Control4
    OpInfo::read("controller_check", "Is a Control4 controller reachable with everything that is needed: ping, ports 5021, 443 and 5810, and whether it is the main controller. Needs no sign-in and sends nothing to the Director").args("{ address: string }"),
    OpInfo::read("announcements", "What devices say about themselves, live: SDDP (Control4, also when somebody presses an identify button), SSDP and mDNS. on: true starts to listen, search: true asks everybody to answer now. Stops by itself when nobody reads for 90 seconds")
        .args("{ on?: boolean, search?: boolean }"),
    // Cameras
    OpInfo::read("camera", "Everything an ONVIF camera says: maker, model, firmware, clock, streams, network. Without a sign-in only what it tells everybody")
        .args("{ address: string }"),
    OpInfo::read("camera_sign_in", "Sign in to a camera with what a person typed. Tried once, never guessed. remember: true keeps it in the keychain of this computer")
        .args("{ address: string, user: string, password: string, remember?: boolean }"),
    OpInfo::read("camera_sign_out", "Forget the sign-in of a camera").args("{ address: string }"),
    OpInfo::read("camera_picture", "One picture from a camera, as base64").args("{ address: string, profile?: string }"),
    OpInfo::write("camera_move", "Move a camera: left, right, up, down, in, out, stop, home, or preset. A move stops by itself after five seconds")
        .args("{ address: string, go: string, speed?: number, preset?: string, profile?: string }"),
    OpInfo::read("project_cameras", "The cameras of the open Control4 project as their drivers have them: address, video address, user name, and sign_in: the driver has a password (it is never in the answer). Also cameras that only a recorder like UniFi Protect shows"),
    OpInfo::read("project_camera_picture", "One picture (base64) of a camera of the project, from the address its driver uses and with the driver's sign-in").args("{ id: number }"),
    OpInfo::read("project_camera_test", "Play the video of a camera of the project for a moment and say how it went, step by step").args("{ id: number, seconds?: number }"),
    OpInfo::read("camera_live", "Play the live video (RTSP, H.264) of a camera of the project by its id, or of a found one by its address. Starts it or joins the one that runs, and says how it goes: state (starting, playing, waiting: broke off and is tried again, stopped: cannot work, ended: nobody looked), why in plain words, codec, width, height, fps, lost packets, and stream, the number under which the window takes the pictures. It ends by itself three seconds after nobody looks. seconds: look on for that long before answering (at most 20). large: the larger video instead of the small one. A refused sign-in is not tried again by itself; again: true tries it once more")
        .args("{ id?: number, address?: string, profile?: string, large?: boolean, seconds?: number, again?: boolean }"),
    OpInfo::write("camera_sign_in_project", "Sign in to a found camera with the user name and password that a camera driver of the open project has. Nothing in the project changes")
        .args("{ address: string, id: number, remember?: boolean }"),
    OpInfo::read("stream_test", "Test a video address step by step and say whether the fault is in the camera or somewhere else")
        .args("{ url: string, seconds?: number }"),
    OpInfo::read("sign_ins", "Which devices have a sign-in in this program: device and user name, never the password"),
    OpInfo::read("sign_out", "Forget a sign-in. device is a key of sign_ins").args("{ device: string }"),
    // Power, reservations, telephones
    OpInfo::read("outlets", "A WattBox: model, power, and every outlet with its name, whether it is on, and what it draws").args("{ address: string }"),
    OpInfo::read("outlet_sign_in", "Sign in to a WattBox with what a person typed. Tried once, never guessed").args("{ address: string, user: string, password: string, remember?: boolean }"),
    OpInfo::write("outlet_set", "Switch one outlet of a WattBox: restart (off for a moment, the box does it alone), on or off. Without confirm: true it only says what would lose power. Never all outlets at once")
        .args("{ address: string, outlet: number, do: 'restart'|'on'|'off', confirm?: boolean }"),
    OpInfo::read("leases", "Address reservations of a router (MikroTik over its REST service). kind other: this router has only its web page. plain: true allows a router without encryption")
        .args("{ router: string, plain?: boolean }"),
    OpInfo::read("router_sign_in", "Sign in to a router with what a person typed. Tried once, never guessed").args("{ address: string, user: string, password: string, remember?: boolean, plain?: boolean }"),
    OpInfo::write("lease_fix", "Always give a device the same address: makes its lease a reservation, or adds one, and reads it back").args("{ router: string, mac: string, address: string, name?: string, plain?: boolean }"),
    OpInfo::write("lease_free", "Take a reservation away. Without confirm: true it only says for which device").args("{ router: string, id: string, confirm?: boolean, plain?: boolean }"),
    // UniFi
    OpInfo::read("unifi_consoles", "Is somebody signed in to UniFi, and the consoles of that key. The other unifi ops take the id of one as console; with only one it can be left out").args("{ again?: boolean }"),
    OpInfo::read("unifi_sign_in", "Sign in to UniFi with an API key that a person pasted (made at unifi.ui.com, Settings, API Keys). Tried once; only one that works is kept. The key is never in an answer").args("{ key_secret: string, remember?: boolean }"),
    OpInfo::read("unifi_sign_out", "Forget the UniFi key on this computer"),
    OpInfo::read("unifi_devices", "The UniFi devices of a console: name, model, kind, address, MAC address, online, how many ports and outlets. only_person: only a person may restart it. Kept for a minute; again: true reads anew").args("{ console?: string, again?: boolean }"),
    OpInfo::read("unifi_ports", "The ports of a UniFi switch: link, speed, power over the cable, and what is plugged in. device is its MAC address").args("{ console?: string, device: string, again?: boolean }"),
    OpInfo::read("unifi_outlets", "The power outlets of UniFi devices that have some: name, on or off, watts. They can only be read here").args("{ console?: string, device?: string, again?: boolean }"),
    OpInfo::read("unifi_links", "What is plugged in where, as UniFi sees it now: each device, and the switch and port (socket) it is plugged into. device and on are MAC addresses. known false: UniFi shows no switch").args("{ console?: string, again?: boolean }"),
    OpInfo::read("unifi_addresses", "The fixed addresses of a UniFi console, and the address of everything that is connected now").args("{ console?: string, again?: boolean }"),
    OpInfo::write("unifi_address_fix", "Always give a device the same address (without address: the one it has now), and read it back. Without confirm: true it only says what would happen").args("{ console?: string, mac: string, address?: string, confirm?: boolean }"),
    OpInfo::write("unifi_address_free", "Take a fixed address away again, and read it back. Without confirm: true it only says for which device").args("{ console?: string, mac: string, confirm?: boolean }"),
    OpInfo::write("unifi_restart", "Restart a UniFi device, or with port take the power off one port for a moment so that what is plugged into it starts again. Without confirm: true it only says what loses power or connection. Where the house needs it to stay online, or nobody knows what is plugged in: unifi_network_restart").args("{ console?: string, device: string, port?: number, confirm?: boolean }"),
    OpInfo::write("unifi_network_restart", "Restart a UniFi device or a port that the house may need to stay online, or where nobody knows what is plugged in: for a person only, who types its name").args("{ console?: string, device: string, port?: number, confirm?: boolean }").person(),
    OpInfo::read("sip_test", "Is a SIP server there, does this user name and password work, and who is signed in with it. Changes nothing on the server and calls nobody")
        .args("{ server: string, port?: number, transport?: 'udp'|'tcp', domain?: string, user?: string, password?: string }"),
    OpInfo::write("sip_call_test", "sip_test, and then a call from this computer to itself: signs in for a minute, calls its own name, refuses the call as busy and signs out. Left out when another device is signed in with this name, so that nothing can ring")
        .args("{ server: string, port?: number, transport?: 'udp'|'tcp', domain?: string, user: string, password: string }"),
    // Ping, the way, names
    OpInfo::read("watch_start", "Ping one or many addresses until it is stopped. Give every in milliseconds (1000)").args("{ targets: string[], every?: number }"),
    OpInfo::read("watch_stop", "Stop watching one address, or all. forget: true also takes it off the list").args("{ id?: number, forget?: boolean }"),
    OpInfo::read("watches", "The watched addresses: answer times, loss, jitter, times without an answer").args("{ minutes?: number, points?: number }"),
    OpInfo::read("trace", "The routers on the way to an address, each asked three times").args("{ target: string }"),
    OpInfo::read("way_start", "Measure the way to an address again and again, every step once a second, until way_stop (four hours at most)").args("{ target: string }"),
    OpInfo::read("way_stop", "Stop measuring the way"),
    OpInfo::read("way", "The way that is measured: loss, average and worst time of every step"),
    OpInfo::read("dhcp_check", "Who hands out addresses (DHCP) on the network of this computer, to find a second server. asked false: this system does not let it ask for offers, so it only tells whom this computer has its address from and which devices listen for such questions"),
    OpInfo::read("dns", "Look a name or an address up, at every name server of this computer or at the given ones. note says when this network answers for a server outside itself, so that an answer proves nothing about that server")
        .args("{ name: string, type?: 'A'|'AAAA'|'CNAME'|'MX'|'TXT'|'NS'|'SRV'|'PTR'|'SOA', servers?: string[] }"),
    // Wi-Fi
    OpInfo::read("wifi", "The Wi-Fi networks this computer hears: channel, width, strength in dBm, security, and how much of it falls on each Zigbee channel, with the cleanest ones. Measured where this computer stands. again: false only reads what the system already heard; trace: a network id whose strength over time is wanted")
        .args("{ adapter?: string, again?: boolean, trace?: string }"),
    // Speed
    OpInfo::read("speed_test", "Measure how fast data moves, both ways, with the answer time before and during. to: 'internet' uses a public server and up to the given megabytes each way (400); an address tests to a computer that runs this program or iperf3 -s")
        .args("{ to: 'internet'|string, seconds?: number, megabytes?: number, server?: string, port?: number, streams?: number }"),
    OpInfo::read("speed_partners", "Which computers of the list take a speed test right now (ready), and which do not (not). Each is only asked whether the port of the test is open"),
    OpInfo::read("speed_stop", "Stop the running speed test"),
    OpInfo::read("speeds", "The speed tests of this job, newest first"),
    OpInfo::read("speed_serve", "Let other computers test their speed against this one (this program or iperf3) until service_stop").args("{ port?: number }"),
    // Terminal
    OpInfo::read("term_open", "Open a terminal: ssh, telnet, tcp, udp or serial. Asks once whether a new device is the right one: send its fingerprint back as trust, only after a person agreed. What the device says is kept in a log file")
        .args("{ kind: 'ssh'|'telnet'|'tcp'|'udp'|'serial', host?: string, port?: number, user?: string, password?: string, key_file?: string, remember?: boolean, trust?: string, path?: string, baud?: number, data_bits?: number, stop_bits?: number, parity?: 'none'|'odd'|'even', flow?: 'none'|'hardware'|'software', enter?: 'cr'|'lf'|'crlf', echo?: boolean, log?: boolean, model?: string, cols?: number, rows?: number }"),
    OpInfo::write("term_send", "Type into a terminal. The text goes in secret, because it can be a password and must not be logged. \\r is Enter").args("{ id: number, secret: string }"),
    OpInfo::read("term_screen", "What a terminal shows, with its colours. back: lines before the screen").args("{ id: number, back?: number }"),
    OpInfo::read("term_text", "What a terminal showed, as plain text").args("{ id: number, lines?: number }"),
    OpInfo::read("term_size", "Give a terminal another size").args("{ id: number, cols: number, rows: number }"),
    OpInfo::read("term_close", "Close a terminal").args("{ id: number }"),
    OpInfo::read("terms", "The open terminals, the files on their way (ways), and what came of those whose end nobody waited for (late)"),
    OpInfo::read("serial_ports", "The serial ports of this computer"),
    OpInfo::read("term_logs", "The kept logs of terminals, newest first; with a name the text of one").args("{ name?: string }"),
    OpInfo::read("commands", "The saved commands for each model of device"),
    OpInfo::read("command_set", "Keep a command for a model, or delete it by leaving the text out").args("{ model: string, name: string, text?: string }"),
    OpInfo::read("files", "The files of a device over an open SSH terminal").args("{ id: number, path?: string }"),
    OpInfo::read("file_get", "Fetch a file from a device into a folder of this computer. An older file is never overwritten. With running: true in the answer it is still on its way; its end comes as the event net.file")
        .args("{ id: number, from: string, to: string }"),
    OpInfo::write("file_put", "Send a file to a device. An existing file is only replaced with replace: true. With running: true in the answer it is still on its way")
        .args("{ id: number, from: string, to?: string, replace?: boolean }"),
    OpInfo::read("file_stop", "Stop a file on its way. way: the number in the event net.file").args("{ way: number }"),
    // Small tools
    OpInfo::read("subnet", "Work out a subnet: mask, first and last address, how many").args("{ text: string }"),
    OpInfo::read("maker", "The maker of a MAC address, or the MAC prefixes of a maker").args("{ text: string }"),
    OpInfo::write("wake", "Wake a computer or a device on this network (Wake on LAN)").args("{ mac: string }"),
    OpInfo::write("web_request", "Send any web request and see everything that comes back, with times and the certificate")
        .args("{ url: string, method?: string, headers?: [[string, string]], body?: string, user?: string, password?: string }"),
    OpInfo::read("snmp_walk", "Everything a device says over SNMP under one number. The community word must be given; none is tried").args("{ address: string, community_secret: string, root?: string, v1?: boolean }"),
    OpInfo::read("switch_ports", "The ports of a switch over SNMP: up or not, speed, errors. slow marks a 100 Mb link where others have more: often a bad cable").args("{ address: string, community_secret: string }"),
    OpInfo::read("listen", "Show everything that is sent to a port of this computer (syslog, triggers, tests)").args("{ kind: 'udp'|'tcp', port: number }"),
    OpInfo::read("share_folder", "Let devices fetch files from one folder over web or TFTP (firmware). Read only, but open to everybody on the network until it is stopped").args("{ kind: 'web'|'tftp', folder: string, port?: number }"),
    OpInfo::read("services", "What listens or shares now, and what was heard"),
    OpInfo::read("service_stop", "Stop one listener or shared folder, or all").args("{ id?: number }"),
];

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    #[cfg(unix)]
    if let Some(r) = outside::ask(op, &args, ctx).await {
        return r;
    }
    local(op, args, ctx).await
}
async fn local(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    answer(op, args, ctx).await.map_err(|mut x| {
        // The device was slow. (With the code "timeout" the program would say that the controller was.)
        if x.status == 504 && matches!(op, "outlet_set" | "lease_fix" | "lease_free") {
            x.message += " The change may have happened all the same: look before you repeat it.";
        }
        x
    })
}
async fn answer(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    let e = engine(ctx)?;
    match op {
        "networks" => {
            let nics = sys::nics();
            let all: Vec<Value> = nics
                .iter()
                .map(|n| {
                    let mut v = json!(n);
                    v["range"] = json!(target::usual(n));
                    v["whole"] = json!(n.prefix >= 22);
                    v
                })
                .collect();
            Ok(json!({ "computer": sys::host_name(), "networks": all, "known": e.known_nets().await, "usual_ports": services::PORTS.len(), "deep_ports": services::PORTS.len() + services::MORE.len() }))
        }
        "networks_find" => nets::find(&e).await,
        "network_add" => {
            e.net_add(a.str("range")?)?;
            Ok(json!({ "known": e.known_nets().await }))
        }
        "network_forget" => {
            e.net_forget(a.str("range")?);
            Ok(json!({ "known": e.known_nets().await }))
        }
        "scan_start" => {
            let mode = if a.has("mode") { a.parse_key("mode")? } else { Default::default() };
            let speed = if a.has("speed") { a.parse_key("speed")? } else { Default::default() };
            let known = e.known_nets().await;
            let ranges = match a.opt_str("ranges")? {
                Some(r) if r.trim().eq_ignore_ascii_case("all") => Some(nets::all(&known)?),
                r => r.map(str::to_string),
            };
            let outside_ok = a.bool_or("allow_outside", false)? || ranges.as_deref().is_some_and(|r| nets::covers(&known, r));
            let plan = scan::plan(ranges.as_deref(), mode, speed, outside_ok, sys::nics())?;
            let near = plan.nics.iter().find(|n| n.gateway.is_some() && plan.ips.iter().any(|ip| target::in_net(*ip, n.ip, n.prefix)));
            if let Some(g) = near.and_then(|n| n.gateway) {
                e.check_site(sys::neighbours().await.remove(&g).map(|n| n.mac), a.bool_or("same_site", false)?)?;
            }
            let (ranges, total) = (plan.ranges.clone(), plan.ips.len());
            scan::start(&e, plan, a.bool_or("instead", false)?)?;
            Ok(json!({ "ranges": ranges, "addresses": total }))
        }
        "scan_stop" => Ok(json!({ "stopped": scan::stop(&e) })),
        "devices" => {
            e.same_house().await;
            let end = tokio::time::Instant::now() + std::time::Duration::from_secs(110);
            while a.bool_or("wait", false)? && e.live.lock().unwrap().status.running && tokio::time::Instant::now() < end {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            }
            Ok(e.devices())
        }
        "device" => {
            let d = e.device(a.opt_i64("id")?, a.opt_str("address")?)?;
            let user = e.who("camera", &d.ip);
            Ok(json!({ "device": d, "camera_user": user }))
        }
        "port_check" => {
            let s = ports::start(&e, a.str("address")?, a.str_or("ports", "usual")?)?;
            if a.bool_or("wait", false)? { Ok(ports::wait(&e).await) } else { Ok(json!(s)) }
        }
        "port_check_stop" => Ok(json!({ "stopped": ports::stop(&e) })),
        "device_set" => Ok(json!(e.set_own(a.i64("id")?, a.opt_str("name")?, a.opt_str("note")?, a.opt_str("kind")?)?)),
        "device_forget" => e.forget(a.i64("id")?).map(|()| json!({ "ok": true })),
        "jobs" => Ok(e.jobs()),
        "job_open" => {
            e.job_open(a.str("name")?)?;
            e.same_house().await;
            Ok(e.devices())
        }
        "job_delete" => {
            if !a.bool_or("confirm", false)? {
                return Err(AreaError::bad_request("Deleting a job removes its list and its saved scans for good. Say confirm: true."));
            }
            e.job_delete(a.str("name")?).map(|()| json!({ "ok": true }))
        }
        "scans" => Ok(e.scans()),
        "scan_compare" => e.compare(a.i64("older")?, a.i64("newer")?),
        "list_set" => {
            let (text, from) = match a.opt_str("path")? {
                Some(p) => (
                    std::fs::read(p).map(|b| String::from_utf8_lossy(&b[..b.len().min(4 << 20)]).into_owned()).map_err(|x| AreaError::not_found(format!("{p} could not be read: {x}")))?,
                    std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                ),
                None => (a.str("text")?.to_string(), "pasted".to_string()),
            };
            let list = engine::read_list(&text);
            if list.is_empty() && !text.trim().is_empty() {
                return Err(AreaError::bad_request("There is no IP address in this text."));
            }
            let n = list.len();
            e.set_list(list, &from);
            Ok(json!({ "lines": n }))
        }
        "list_check" => Ok(e.check_list(if a.has("entries") { Some(a.parse_key("entries")?) } else { None })),
        "project_check" => e.check_project(a.str("project")?, a.parse_key("entries")?, a.bool_or("anyway", false)?),
        "project_accept" => {
            e.accept(a.i64("device_id")?, a.i64("binding_id")?, a.str("address")?);
            Ok(json!({ "ok": true }))
        }
        "controller_check" => control4::check(&e, ip(&a, "address")?).await,
        "announcements" => Ok(announce::read(&e, if a.has("on") { Some(a.bool_or("on", true)?) } else { None }, a.bool_or("search", false)?).await),
        "export" => {
            let (job, devices) = {
                let j = e.job.lock().unwrap();
                (j.name.clone(), j.devices.clone())
            };
            let devices = match a.opt_i64("scan")? {
                Some(at) => e.scan(at)?.devices,
                None => devices,
            };
            let p = export::write(&devices, &job, a.str_or("format", "")?, a.opt_str("path")?)?;
            Ok(json!({ "path": p.display().to_string(), "devices": devices.len() }))
        }
        "camera" => Ok(json!(camera::read(&e, a.str("address")?).await?)),
        "camera_sign_in" => {
            let l = logins::typed(a.str("user")?, a.str("password")?)?;
            camera::sign_in(&e, a.str("address")?, l, a.bool_or("remember", false)?).await
        }
        "project_cameras" => Box::pin(project_cam::list(ctx)).await,
        "project_camera_picture" => Box::pin(project_cam::picture(ctx, a.i64("id")?)).await,
        "project_camera_test" => Box::pin(project_cam::test(ctx, a.i64("id")?, a.i64_or("seconds", 5)?.max(1) as u64)).await,
        "camera_sign_in_project" => Box::pin(project_cam::sign_in(&e, ctx, a.str("address")?, a.i64("id")?, a.bool_or("remember", false)?)).await,
        "camera_live" => {
            let large = a.bool_or("large", false)?;
            let found = match a.opt_i64("id")? {
                Some(id) => Box::pin(project_cam::stream(ctx, id, large)).await,
                None => camera::stream(&e, a.str("address")?, a.opt_str("profile")?, large).await,
            };
            // A camera without a video is a state like any other, not a fault. Only a wrong question is one.
            let (url, login) = match found {
                Ok(f) => f,
                Err(x) if matches!(x.status, 400 | 404) => return Err(x),
                Err(x) => return Ok(video::none(&x)),
            };
            let watch = std::time::Duration::from_secs(a.i64_or("seconds", 0)?.clamp(0, 20) as u64);
            video::live(&e.dir, &url, login, a.bool_or("again", false)?, watch).await
        }
        "camera_sign_out" => {
            camera::sign_out(&e, a.str("address")?).await;
            Ok(json!({ "ok": true }))
        }
        "camera_picture" => {
            let (kind, b) = camera::snapshot(&e, a.str("address")?, a.opt_str("profile")?).await?;
            Ok(json!({ "type": kind, "bytes": b.len(), "data": base64::engine::general_purpose::STANDARD.encode(b) }))
        }
        "camera_move" => {
            let speed = if a.has("speed") { a.f64("speed")? as f32 } else { 0.5 };
            camera::ptz(&e, a.str("address")?, a.opt_str("profile")?, a.str("go")?, speed, a.opt_str("preset")?).await?;
            Ok(json!({ "ok": true }))
        }
        "stream_test" => Ok(json!(camera::stream_test(&e, a.str("url")?, a.i64_or("seconds", 4)? as u64).await?)),
        "sign_ins" => Ok(e.logins.list(&e.dir)),
        "sign_out" => {
            e.logins.forget(&e.dir, a.str("device")?).await;
            Ok(json!({ "ok": true }))
        }
        "outlets" => wattbox::read(&e, ip(&a, "address")?).await,
        "outlet_sign_in" => wattbox::sign_in(&e, ip(&a, "address")?, logins::typed(a.str("user")?, a.str("password")?)?, a.bool_or("remember", false)?).await,
        "outlet_set" => wattbox::set(&e, ip(&a, "address")?, a.i64("outlet")?, a.str("do")?, a.bool_or("confirm", false)?).await,
        "leases" => leases::read(&e, ip(&a, "router")?, a.bool_or("plain", false)?).await,
        "router_sign_in" => leases::sign_in(&e, ip(&a, "address")?, logins::typed(a.str("user")?, a.str("password")?)?, a.bool_or("remember", false)?, a.bool_or("plain", false)?).await,
        "lease_fix" => leases::fix(&e, ip(&a, "router")?, a.str("mac")?, ip(&a, "address")?, a.str_or("name", "")?, a.bool_or("plain", false)?).await,
        "lease_free" => leases::free(&e, ip(&a, "router")?, a.str("id")?, a.bool_or("confirm", false)?, a.bool_or("plain", false)?).await,
        "unifi_consoles" => unifi::consoles(&e, a.bool_or("again", false)?).await,
        "unifi_sign_in" => unifi::sign_in(&e, a.str("key_secret")?, a.bool_or("remember", false)?).await,
        "unifi_sign_out" => Ok(unifi::sign_out(&e).await),
        "unifi_devices" => unifi::devices(&e, &a).await,
        "unifi_ports" => unifi::ports(&e, &a).await,
        "unifi_outlets" => unifi::outlets(&e, &a).await,
        "unifi_links" => unifi::links(&e, &a).await,
        "unifi_addresses" => unifi::addresses(&e, &a).await,
        "unifi_address_fix" => Box::pin(unifi::address_fix(&e, &a)).await,
        "unifi_address_free" => Box::pin(unifi::address_free(&e, &a)).await,
        "unifi_restart" => Box::pin(unifi::restart(&e, &a, false)).await,
        "unifi_network_restart" => Box::pin(unifi::restart(&e, &a, true)).await,
        "sip_test" | "sip_call_test" => {
            let server = a.str("server")?.trim().trim_start_matches("sip:").to_string();
            if server.is_empty() || server.contains([' ', '/', '@', '<', '>', '\r', '\n']) {
                return Err(AreaError::bad_request("Type the name or the address of the SIP server."));
            }
            let domain = a.str_or("domain", "")?.trim().to_string();
            if domain.contains([' ', '<', '>', '\r', '\n']) {
                return Err(AreaError::bad_request("This domain is not a name."));
            }
            let user = a.str_or("user", "")?;
            let login = if user.trim().is_empty() { None } else { Some(logins::typed(user, a.str_or("password", "")?)?) };
            if login.as_ref().is_some_and(|l| l.user.contains([' ', '<', '>', '@', ';'])) {
                return Err(AreaError::bad_request("Type only the user name, without the server."));
            }
            let ask = sip::Ask { server, port: port(&a)?.unwrap_or(5060), tcp: a.str_or("transport", "udp")?.eq_ignore_ascii_case("tcp"), domain, login };
            if op == "sip_test" { sip::test(&ask).await } else { sip::call(&ask).await }
        }
        "watch_start" => {
            let t: Vec<String> = a.parse_key("targets")?;
            Ok(json!({ "ids": watch::Watches::start(&e, &t, a.i64_or("every", 1000)?.max(0) as u64).await? }))
        }
        "watch_stop" => {
            e.watches.stop(a.opt_i64("id")?, a.bool_or("forget", false)?);
            Ok(json!({ "ok": true }))
        }
        "watches" => Ok(e.watches.read(a.i64_or("minutes", 5)?, a.i64_or("points", 600)?.clamp(10, 5000) as usize)),
        "trace" => watch::trace(&e, a.str("target")?).await,
        "way_start" => watch::way_start(&e, a.str("target")?).await,
        "way_stop" => {
            watch::way_stop(&e);
            Ok(watch::way(&e))
        }
        "way" => Ok(watch::way(&e)),
        "dhcp_check" => dhcp::check(&e).await,
        "dns" => {
            let servers: Vec<String> = if a.has("servers") { a.parse_key("servers")? } else { vec![] };
            watch::dns(a.str("name")?, a.str_or("type", "A")?, &servers).await
        }
        "wifi" => wifi::look(&e, a.opt_str("adapter")?, a.bool_or("again", true)?, a.opt_str("trace")?).await,
        "speed_test" => {
            let ask = speed::Ask {
                to: a.str("to")?,
                server: a.str_or("server", "")?,
                port: port(&a)?.unwrap_or(speed::PORT),
                seconds: a.i64_or("seconds", 8)?.clamp(2, 30) as u64,
                streams: a.i64_or("streams", 4)?.clamp(1, 16) as usize,
                most: a.i64_or("megabytes", 400)?.clamp(1, 20_000) as u64 * 1_000_000,
            };
            speed::test(&e, ask).await
        }
        "speed_stop" => {
            speed::stop(&e);
            Ok(json!({ "ok": true }))
        }
        "speeds" => Ok(speed::kept(&e)),
        "speed_partners" => Ok(Box::pin(speed::partners(&e)).await),
        "speed_serve" => Ok(json!({ "id": speed::serve(&e, port(&a)?.unwrap_or(speed::PORT)).await? })),
        "term_open" => terminal::open(&e, a.parse()?).await,
        "term_send" => terminal::Terminals::send(&e, a.i64("id")?, a.str("secret")?).map(|()| json!({ "ok": true })),
        "term_screen" => e.terminals.screen(a.i64("id")?, a.i64_or("back", 0)?.max(0) as usize),
        "term_text" => e.terminals.text(a.i64("id")?, a.i64_or("lines", 200)?.clamp(1, 5000) as usize),
        "term_size" => e.terminals.resize(a.i64("id")?, a.i64("cols")?.clamp(1, 1000) as u16, a.i64("rows")?.clamp(1, 1000) as u16).map(|()| json!({ "ok": true })),
        "term_close" => {
            e.terminals.close(a.i64("id")?);
            Ok(json!({ "ok": true }))
        }
        "terms" => {
            let mut v = e.terminals.list();
            let (ways, late) = e.ways.list();
            (v["ways"], v["late"]) = (json!(ways), json!(late));
            Ok(v)
        }
        "serial_ports" => Ok(terminal::ports()),
        "term_logs" => match a.opt_str("name")? {
            Some(n) => terminal::log_text(&e.dir, n),
            None => Ok(terminal::logs(&e.dir)),
        },
        "commands" => Ok(json!({ "commands": terminal::commands(&e.dir) })),
        "command_set" => terminal::command_set(&e.dir, a.str("model")?, a.str("name")?, a.opt_str("text")?),
        "files" => files::list(&e, a.i64("id")?, a.str_or("path", "")?).await,
        "file_get" => files::get(&e, a.i64("id")?, a.str("from")?, a.str("to")?).await,
        "file_put" => files::put(&e, a.i64("id")?, a.str("from")?, a.str_or("to", "")?, a.bool_or("replace", false)?).await,
        "file_stop" => Ok(json!({ "stopped": e.ways.stop(a.i64("way")?) })),
        "subnet" => tools::subnet(a.str("text")?),
        "maker" => Ok(tools::maker(a.str("text")?)),
        "wake" => tools::wake(a.str("mac")?).await,
        "web_request" => {
            let headers = if a.has("headers") { a.parse_key("headers")? } else { vec![] };
            let login = match a.opt_str("user")? {
                Some(u) if !u.is_empty() => Some(logins::typed(u, a.str_or("password", "")?)?),
                _ => None,
            };
            tools::web(a.str_or("method", "GET")?, a.str("url")?, headers, a.opt_str("body")?.map(str::to_string), login).await
        }
        "snmp_walk" => tools::walk(ip(&a, "address")?, a.str("community_secret")?, a.str_or("root", "")?, a.bool_or("v1", false)?).await,
        "switch_ports" => tools::switch_ports(ip(&a, "address")?, a.str("community_secret")?).await,
        "listen" => Ok(json!({ "id": tools::listen(&e, a.str("kind")? == "udp", port(&a)?.ok_or_else(|| AreaError::bad_request("Give the port."))?).await? })),
        "share_folder" => Ok(json!({ "id": tools::serve(&e, a.str("kind")?, a.str("folder")?, port(&a)?).await? })),
        "services" => Ok(e.services.read()),
        "service_stop" => {
            e.services.stop(a.opt_i64("id")?);
            Ok(json!({ "ok": true }))
        }
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// An IPv4 address out of an argument.
fn ip(a: &Args, key: &str) -> AreaResult<Ipv4Addr> {
    a.str(key)?.trim().parse().map_err(|_| AreaError::bad_request(format!("\"{}\" is not an IP address.", a.str(key).unwrap_or(""))))
}

fn port(a: &Args) -> AreaResult<Option<u16>> {
    a.opt_i64("port")?.map(|p| u16::try_from(p).map_err(|_| AreaError::bad_request("A port is a number from 0 to 65535."))).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_names_are_unique_and_described() {
        let mut seen = std::collections::HashSet::new();
        for op in OPS {
            assert!(seen.insert(op.name), "{} is listed twice", op.name);
            assert!(op.summary.len() > 10, "{} needs a summary", op.name);
        }
    }
}
