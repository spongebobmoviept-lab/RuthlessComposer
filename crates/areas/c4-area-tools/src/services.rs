//! What the programs on a controller are for, in plain words, and what stands still without them.
//!
//! The names are the answer of a real EA-1 (OS 3.4.2) to `status` on 2026-12-25, and a few that other versions have.
//! Control4 does not publish what each one does. `sure: false` marks what is only read from the name of the program.
use c4_ctx::{json, Value};

pub struct Service {
    pub name: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    /// What stops working while it is off.
    pub off: &'static str,
    pub sure: bool,
}
const fn s(name: &'static str, title: &'static str, about: &'static str, off: &'static str) -> Service { Service { name, title, about, off, sure: true } }
const fn guess(name: &'static str, title: &'static str, about: &'static str, off: &'static str) -> Service { Service { name, title, about, off, sure: false } }

pub const SERVICES: &[Service] = &[
    s("director", "Director", "The brain of the system. It holds the project and runs every device, driver and all programming.", "The whole house: no lights, scenes, remotes, apps or programming. This program loses its connection too."),
    s("navigator", "On-screen Navigator", "Draws the Control4 menus on the TV that is connected to this controller.", "The on-screen menus on the TV. Touch screens and phones go on."),
    s("broker", "App connection", "The door that phones, tablets and touch screens use to talk to Director.", "The Control4 app and touch screens may lose the house."),
    s("nginx", "Web server", "Answers web requests to the controller and hands them to the right program.", "App connections, pictures and web pages of drivers."),
    s("sysmand", "System Manager", "Answers this page. It starts and stops the other services.", "Nobody could start anything again from here."),
    s("zserver2", "Zigbee server", "Runs the Zigbee mesh: keypads, dimmers, switches, locks and Zigbee remotes.", "Everything on Zigbee, until it is back and the devices have joined again."),
    s("zserver", "Zigbee server", "Runs the Zigbee mesh: keypads, dimmers, switches, locks and Zigbee remotes.", "Everything on Zigbee, until it is back and the devices have joined again."),
    s("zap", "Zigbee access point", "The Zigbee radio of this controller. It carries the traffic between the mesh and the Zigbee server.", "Zigbee devices that reach the house through this controller."),
    s("zwaved", "Z-Wave", "Runs Z-Wave devices.", "Z-Wave devices. Nothing, when the house has none."),
    s("ioserver", "Controller ports", "Works the ports on the back of the controller: infrared, serial, contacts and relays.", "Everything wired to those ports, such as TVs run by infrared."),
    s("audio3server", "Audio server", "Sends music from this controller to the rooms.", "Music that plays from this controller."),
    s("audio3client", "Audio player", "Plays music on the audio outputs of this controller.", "Sound from this controller's own outputs."),
    s("mediamanager", "Media library", "Keeps the list of the stored music and films.", "Scanning and browsing stored media."),
    s("spotifyd", "Spotify Connect", "Lets Spotify play to the rooms.", "Spotify Connect only."),
    guess("shaird", "AirPlay", "Receives AirPlay sound from Apple devices.", "AirPlay to the rooms."),
    s("appled", "Apple TV and HomeKit", "Works with Apple TVs, including Siri from a Halo remote.", "Control of Apple TVs that use it, and Siri through the remote."),
    s("voiced", "Voice", "Carries the voice button of the Halo remotes.", "Talking into a remote."),
    guess("vidmand", "Video manager", "Manages video on this controller.", "Probably camera or on-screen video."),
    s("freeswitch", "Intercom", "The telephone exchange of the house: calls between touch screens, door stations and phones.", "Intercom and door station calls."),
    guess("stunserver", "Intercom helper", "Helps intercom calls find their way through a router.", "Some intercom calls from outside. It is normally off."),
    s("sddpd", "Device discovery (SDDP)", "Finds Control4-ready devices on the network, and lets Composer find this controller.", "Discovery of new devices. What is identified already goes on."),
    s("avahi-daemon", "Discovery (Bonjour)", "Announces this controller on the network and finds Apple-style devices.", "Finding AirPlay, Apple TV and similar devices."),
    s("mosquitto", "Message bus (MQTT)", "Passes messages between the programs on the controller and to some devices.", "Programs that talk over it, Zigbee and voice among them."),
    s("redis-server", "Short-term memory", "A small fast database that other programs keep things in.", "Only programs that use it. It is off on some controllers."),
    guess("cerebellum", "Remote control server", "Serves the newer handheld remotes.", "Probably Neeo and Halo remotes."),
    guess("remote_keyd", "Remote keys", "Passes the key presses of remotes on.", "Probably key presses of some remotes."),
    guess("imageservice", "Pictures", "Prepares cover art and pictures for the screens.", "Cover art and pictures on screens."),
    guess("c4server", "Control4 server", "A part of the system that other programs lean on.", "Not known. Leave it on."),
    guess("c4rmengined", "Remote management", "Looks after the controller from outside.", "Not known. Leave it on."),
    guess("c4lookup", "Lookup", "Looks things up online for other programs, such as details about media.", "Probably details about media."),
    s("raproxyd", "Remote access", "Lets the app and dealers reach the house from outside through Control4.", "The app away from home, and remote service by a dealer."),
    s("openvpn", "Remote access (old)", "The older way for a dealer to reach the house from outside.", "Remote service on old versions. It is normally off."),
    s("ovrc-hub-fob", "OvrC", "Connects this controller to OvrC, where the dealer watches the house.", "This controller and what it reports in OvrC."),
    guess("upmand", "Update manager", "Installs new versions of the Control4 software.", "Updates."),
    guess("health-microservice", "Health", "Watches how the controller is doing.", "Health reports. The house goes on."),
    guess("c4faultd", "Fault recorder", "Writes down crashes and faults.", "Fault reports. The house goes on."),
    guess("c4metricsd", "Usage figures", "Collects figures about use and speed.", "Those figures. The house goes on."),
    s("launchdarkly-microservice", "Feature switches", "Asks Control4 online which new features are switched on for this house.", "New features could stay on or off as they were."),
    guess("login-auditd", "Login record", "Writes down who signs in to the controller.", "That record. The house goes on."),
    s("ipwatchd", "Address watch", "Warns when two devices on the network have the same address.", "That warning. The house goes on."),
    s("ntpd", "Clock", "Keeps the clock of the controller right.", "The clock drifts, and schedules with it."),
    s("crond", "Housekeeping", "Runs small jobs at set times, such as tidying the logs.", "That tidying: the logs could fill up."),
    s("smbd", "File sharing", "Shares the media folder of the controller with computers on the network.", "Copying music and pictures to the controller."),
    s("nmbd", "File sharing name", "Shows the controller by name among the computers on the network.", "Finding that share by name."),
    guess("netusbserver", "USB over the network", "Shares a USB port of the controller over the network.", "USB devices used that way."),
    s("sshd", "Technician login (SSH)", "Lets a technician sign in to the controller itself with a command line.", "That login only. It is normally off."),
];

pub fn find(name: &str) -> Option<&'static Service> { SERVICES.iter().find(|s| s.name == name) }
/// Adds what is known to the rows of `status`.
pub fn explain(rows: &mut Value) {
    for r in rows.as_array_mut().into_iter().flatten() {
        let Some(s) = r["name"].as_str().and_then(find) else { continue };
        (r["title"], r["about"], r["off"], r["sure"]) = (json!(s.title), json!(s.about), json!(s.off), json!(s.sure));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `status` of a real EA-1 on OS 3.4.2, 2026-12-25.
    const REAL: &str = "appled audio3client audio3server avahi-daemon broker c4faultd c4lookup c4metricsd c4rmengined c4server cerebellum crond director freeswitch health-microservice imageservice ioserver ipwatchd launchdarkly-microservice login-auditd mosquitto navigator netusbserver nginx nmbd ntpd openvpn ovrc-hub-fob raproxyd redis-server remote_keyd sddpd shaird smbd spotifyd stunserver upmand vidmand voiced zap zserver2 zwaved";
    #[test]
    fn every_service_of_a_real_controller_is_explained_once() {
        for n in REAL.split(' ') { assert!(find(n).is_some(), "{n} has no explanation") }
        for s in SERVICES { assert_eq!(SERVICES.iter().filter(|o| o.name == s.name).count(), 1, "{}", s.name); assert!(!s.title.is_empty() && s.about.ends_with('.') && s.off.ends_with('.'), "{}", s.name) }
        let mut rows = json!([{ "name": "director", "state": "enabled" }, { "name": "something-new", "state": "enabled" }]);
        explain(&mut rows);
        assert!(rows[0]["title"] == "Director" && rows[1].get("title").is_none());
    }
}
