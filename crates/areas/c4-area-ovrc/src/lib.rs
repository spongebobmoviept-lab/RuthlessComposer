//! Area `ovrc`: Snap One's remote care for houses, inside the program. Sign in once, find the
//! customer, see what is down, restart a thing, switch an outlet, register a controller.
//!
//! The plan, with what is proven and what is not, is `native/OVRC.md`. In short:
//!
//! * [`way`] is the only door out. What must never be sent is refused there by name.
//! * Whatever changes something asks first, with the names in the question: `restart` and `outlet_set`
//!   send nothing, they answer 409 `needs_yes` and leave a question open. Only the op [`answer`](Desk::answer)
//!   says yes to it, and that one is for a person: an AI can ask, and never answer.
//! * Signing in and registering are for a person only. A sign-in is kept in the system's password store
//!   and goes on by itself: the owner decided so on Dec 23.
//! * "Register again" (unregister, then at once register) is one guarded step.
//! * Taking a system over from another dealer is [`takeover`] (`native/OVRC-TAKEOVER.md`): the search and the finish are two
//!   questions, and nothing is called done without the read that proves it.
//! * A new job from nothing, and the road back (`native/OVRC-FULL.md`, slice 1), stands beside it in `takeover/details.rs`,
//!   `takeover/fresh.rs` and `control4.rs`. Nothing here clears a project.
//! * **Never run against the real service.** All tests use the stand-in of [`testing`].

// The stand-in is no part of a program that people get.
#[cfg(all(feature = "testing", not(debug_assertions)))]
compile_error!("the feature `testing` of c4-area-ovrc is for test builds only");

mod account;
mod control4;
mod house;
mod place;
mod power;
mod store;
mod takeover;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
#[cfg(test)]
mod tests;
mod way;
mod wire;

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::time::Instant;
use way::{Tries, Way};
use wire::{Call, Id, Kind, Trouble};

/// The area key.
pub const KEY: &str = "ovrc";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("status", "Is somebody signed in to OvrC, who, since when, what is wanted from the person, where the sign-in is kept, and which questions wait for a person. Asks nobody").quiet(),
    // The words of a search can be a customer's name: quiet keeps them out of the log.
    OpInfo::read("customers", "The customers of the OvrC account with their locations and how many devices are online and offline. search looks at customer, location and street, all words in any order. again: true reads them anew")
        .args("{ search?: string, again?: boolean }")
        .example(r#"{"search":"lake house"}"#)
        .quiet(),
    OpInfo::read("locations", "The locations of one customer: is the hub online, is the router online").args("{ customer: string }"),
    OpInfo::read("devices", "The devices of one location with their state: online, limited, offline or unknown. devices is OvrC's own gear, found is what the hub only saw on the network")
        .args("{ location: string, again?: boolean }"),
    OpInfo::read("device", "One device: what it is, its state now, what can be done with it from here and why not, and for a Control4 controller its states").args("{ id: string }"),
    OpInfo::read("notifications", "What went down and came back in about the last 14 days. up_at null: still down. open: true gives only those")
        .args("{ location?: string, open?: boolean }"),
    OpInfo::read("outlets", "The outlets of a WattBox. known false: OvrC's answer is new to this program, and nothing can be switched").args("{ device: string }"),
    OpInfo::read("controllers", "The Control4 controllers of a location: online, Director, project, registered; each yes, no or unknown").args("{ location: string }"),
    OpInfo::read("controller", "One Control4 controller with what its Control4 account says about the registration").args("{ device: string, location: string }"),
    OpInfo::read("accounts", "The dealer's Control4 accounts by name. taken: it has a controller already. of_house: OvrC has it for this location. A person picks one, never the program")
        .args("{ search?: string, location?: string, again?: boolean }")
        .quiet(),
    OpInfo::read("register_check", "Can this controller be registered now to this Control4 account, and why not. Only reads")
        .args("{ device: string, location: string, account?: string }"),
    OpInfo::read("register_state", "How far a registration is that was sent: does the Control4 account say registered").args("{ device: string, location: string }").quiet(),
    OpInfo::read("register_again_check", "Can \"Register again\" be done: only for a controller that this program saw registered through OvrC before, after OvrC answered that it is registered already while its account has no controller. Only reads")
        .args("{ device: string, location: string, account: string }"),
    OpInfo::read("house", "What OvrC knows about the house of the open project, for every page: customer, address, time zone, devices (OvrC's own gear, seen: what its hub only saw), and facts: the same things in the project beside OvrC's, with same true, false or null (one side says nothing); owner: the owner in the project beside the customer, in the same shape. Signed out or not found is an answer, no error")
        .args("{ again?: boolean }")
        .quiet(),
    OpInfo::read("this_house", "Which location of OvrC is the house of the open project, found by the MAC address of its controller. look: true goes through all locations, a part with each call; looked and of say how far it is. controller: the connected controller with its MAC address, also when OvrC does not have it")
        .args("{ look?: boolean }"),
    OpInfo::write("restart", "Restart one device through OvrC (a restart, not a factory reset). Sends nothing: it puts the question before the person, who answers it in the window (the tab OvrC). Tell the person so, and look at the device afterwards")
        .args("{ device: string }"),
    OpInfo::write("outlet_set", "Switch one WattBox outlet on or off, or restart it (off, then on). outlet is its number, from 1. Sends nothing: it puts the question before the person, who answers it in the window (the tab OvrC). Tell the person so, and read the outlets afterwards")
        .args("{ device: string, outlet: number, do: \"on\" | \"off\" | \"restart\" }"),
    OpInfo::write("outlet_network", "Switch off or restart an outlet that looks like the way to the house, or on: for a person only, who types its name")
        .args("{ device: string, outlet: number, do: \"on\" | \"off\" | \"restart\" }")
        .person(),
    OpInfo::write("answer", "The person's yes or no to an open question: a restart, an outlet, or a step of taking a system over. With yes it is done now. When the question has a type, the person types that name")
        .args("{ ask: string, yes: boolean, typed?: string }")
        .person(),
    OpInfo::write("sign_in", "Sign in to OvrC with email and password. keep (on unless false): the sign-in is kept in the password store of this computer. again: true once more with what is kept")
        .args("{ email?: string, password?: string, keep?: boolean, again?: boolean }")
        .person()
        .local(),
    OpInfo::write("sign_in_code", "The code of the sign-in; again: true asks for a new one").args("{ code_secret?: string, again?: boolean }").person().local(),
    OpInfo::write("sign_in_paste", "Sign in with a request copied out of the browser (Copy as cURL)").args("{ text_secret: string, keep?: boolean }").person().local(),
    OpInfo::write("sign_out", "Sign out of OvrC and forget the sign-in on this computer, in the password store too").person().local(),
    OpInfo::write("dealer_code", "The dealer code, which OvrC needs to show the Control4 accounts. An empty one forgets it").args("{ code_secret: string }").person().local(),
    OpInfo::write("register", "Register a Control4 controller to the Control4 account a person picked, through OvrC. The project is not cleared")
        .args("{ device: string, location: string, account: string, yes: string }")
        .person(),
    OpInfo::write("register_again", "Unregister a controller and at once register it again, in one step, for one that this program saw registered through OvrC before and whose account has no controller now (one with an account goes with account_move). Never for one that was registered in Composer or with the 10-digit code. The project is not cleared")
        .args("{ device: string, location: string, account: string, yes: string, typed: string }")
        .person(),
    OpInfo::write("register_code", "Register the connected controller with the 10-digit registration code").args("{ code_secret: string, yes?: string }").person(),
    // ---- taking a system over (`native/OVRC-TAKEOVER.md`). Every change here only puts its question; the person answers with `answer`.
    // ---- the gear itself (`native/OVRC-FULL.md`, slices 2 and 3). Every change only puts its question; the person answers with `answer`.
    OpInfo::read("links", "What is plugged in where in a house, as OvrC knows it: each device, and the port or the outlet it is plugged into. known false: OvrC has no map")
        .args("{ location: string, again?: boolean }"),
    OpInfo::read("ports", "The ports of a switch or router: name, speed, power, what is plugged into each; network true: the house needs it to stay online (why_network). can_restart: it gives power that can be cut for a moment; restart_by_name: only a person may, with port_network")
        .args("{ device: string, again?: boolean }"),
    OpInfo::read("activities", "What happened lately, newest first: to one device, or in a house to the network or the power").args("{ device?: string, location?: string, of?: \"network\" | \"power\", again?: boolean }"),
    OpInfo::read("clients", "Who is on the network, as OvrC's routers and access points know it: phones, televisions and so on. For a device, a house, or a whole customer (that one only when somebody asks for it)")
        .args("{ device?: string, location?: string, customer?: string, again?: boolean }")
        .quiet(),
    OpInfo::read("overview", "The numbers of a house: online, offline, updates, its address on the internet, the last speed test and the last ping test. Starts no test").args("{ location: string, again?: boolean }"),
    OpInfo::read("totals", "The numbers of the whole company in OvrC: customers, how many need attention, updates, and unseen: notifications nobody looked at"),
    OpInfo::read("reach", "Ping from inside a house, or with trace the way to it: from its hub, or from the device given. Works in the house, so only when somebody asks for it")
        .args("{ location?: string, device?: string, host: string, trace?: boolean }"),
    OpInfo::write("device_change", "Ask the person whether to rename a device in OvrC (at most 30 characters) or to change the note on it, one of the two at a time").args("{ device: string, name?: string, note?: string }").quiet(),
    OpInfo::write("device_room", "Ask the person whether to put devices into a room of OvrC. room is its id from device").args("{ location: string, devices: string[], room: string }"),
    OpInfo::write("device_bell", "Ask the person whether OvrC shall tell him when these devices go down, or not any more. Devices of one house, each with a name").args("{ devices: string[], on: boolean }"),
    OpInfo::write("house_bell", "Ask the person the same for a whole house or a whole customer").args("{ location?: string, customer?: string, on: boolean }"),
    OpInfo::write("device_web", "Ask the person whether to open the own web page of a device from anywhere. His yes gives the link, good for about 15 minutes").args("{ device: string, port?: number }"),
    OpInfo::write("outlet_change", "Ask the person whether to change the name of an outlet, its mode (one of its modes) or its wait before it comes on (1 to 600 seconds, each outlet its own). The power stays as it is. The old settings are kept")
        .args("{ device: string, outlet: number, name?: string, mode?: string, delay?: number }"),
    OpInfo::write("outlets_back", "Ask the person whether to put the names and settings of all outlets back as they were before the last change from this computer").args("{ device: string }"),
    OpInfo::write("names_write", "Ask the person, once for all of them, whether to write names on the outlets of a WattBox (at: the number) or the ports of a switch or router (at: its key from ports). For the names of the plan: compare with outlets or ports first. The old names are kept")
        .args("{ device: string, names: [{ at: string | number, name: string }] }")
        .example(r#"{"device":"aaaaaaaaaaaaaaaaaaaaaa03","names":[{"at":"lan-6","name":"Patio amp"}]}"#),
    OpInfo::write("ports_back", "Ask the person whether to put the names of the ports back as they were before the last change from this computer").args("{ device: string }"),
    OpInfo::write("names_network", "names_write where the house needs one of the ports to stay online, or without names ports_back: for a person only, who types the name of the device")
        .args("{ device: string, names?: [{ at: string | number, name: string }] }")
        .person(),
    OpInfo::write("port_change", "Ask the person whether to rename a port (its key from ports). One the house needs to stay online: port_network").args("{ device: string, port: string, name: string }"),
    OpInfo::write("port_restart", "Ask the person whether to take the power off a port for a moment, so that what is plugged into it starts again. One the house needs to stay online, or where nobody knows what is plugged in: port_network")
        .args("{ device: string, port: string }"),
    OpInfo::write("port_network", "Rename or restart a port, or switch its power on or off, where the house needs it to stay online: for a person only, who types its name").args("{ device: string, port: string, do: \"name\" | \"restart\" | \"on\" | \"off\", name?: string }").person(),
    OpInfo::write("unit_restart", "Restart one unit that hangs behind a controller of its own (video over IP): for a person only, who types its name").args("{ device: string }").person(),
    OpInfo::write("line_test", "Ask the person whether the hub of a house shall test the speed of the internet (the line is full for a moment), or ping").args("{ location: string, do: \"speed\" | \"ping\" }"),
    OpInfo::write("device_forget", "Ask the person whether to take a device that the hub only saw out of OvrC's list. The device itself is not touched").args("{ device: string }"),
    OpInfo::write("hub_log", "Ask the person whether OvrC shall collect the log of the hub of a house. It mails him a link").args("{ location: string }"),
    OpInfo::write("map_look", "Ask the person whether OvrC shall look again what is plugged in where").args("{ location: string }"),
    OpInfo::write("notices_seen", "Ask the person whether to mark all notifications as seen, for him only"),
    OpInfo::write("port_power", "Ask the person whether a port of a switch shall give power to what is plugged into it, or none until it is switched on again. Off where the house needs the port, or where nobody knows what is plugged in: port_network").args("{ device: string, port: string, on: boolean }"),
    // ---- updates (`native/OVRC-FULL.md`, slice 4). Nothing here goes back, so all of it is for a person only.
    OpInfo::read("updates", "What is out of date in a house, in the order it is updated: device, now, state (ready, waiting, running), last: the house hangs on it, os: a controller. again: true asks OvrC anew").args("{ location: string, again?: boolean }"),
    OpInfo::read("update", "The version a device has and the newest one OvrC has for it, with its notes; can and why_not: whether it can be updated now").args("{ device: string, again?: boolean }"),
    OpInfo::read("os_state", "The Control4 OS of a controller: the version now and the new one, in_the_way (what OvrC wants done first), can, why and why_not, and run: how far an update is that runs, with every device of it. Ask again every 5 seconds while run.over is false").args("{ device: string, again?: boolean }").quiet(),
    OpInfo::write("update_start", "Update the firmware of one device, which restarts it: for a person only, who types its name. One device at a time, and none while the last one is not back").args("{ device: string }").person(),
    OpInfo::write("update_stop", "Stop an update that waits and has not begun: for a person only").args("{ device: string }").person(),
    OpInfo::write("os_update", "Update the Control4 OS of a controller and what belongs to it: for a person only, who types its name. No way back. Needs the controller connected and a backup from the last hour. Ask os_state afterwards").args("{ device: string }").person(),
    OpInfo::write("os_stop", "Stop an update of the Control4 OS, when OvrC offers it: for a person only").args("{ device: string }").person(),
    // ---- the network of a house (`native/OVRC-FULL.md`, slice 5). OvrC takes each piece whole; the old one is kept and can be put back.
    OpInfo::read("reservations", "The fixed addresses the router of a house gives: name, address, mac, on, and the device OvrC knows it as; networks: its ranges. Only for a router OvrC has (Araknis, Pakedge); router null: the house has none")
        .args("{ location?: string, device?: string, again?: boolean }"),
    OpInfo::write("reserve", "Ask the person whether the router shall always give a device the same address (without address: the one it has now), or with remove not any more. Give the house (location) or the router (device)")
        .args("{ location?: string, device?: string, mac: string, address?: string, name?: string, remove?: boolean }").quiet()
        .example(r#"{"location":"bbbbbbbbbbbbbbbbbbbbbb01","mac":"00:0F:FF:00:00:08"}"#),
    OpInfo::write("reservations_back", "Ask the person whether to put the fixed addresses of a router back as they were before the last change from this computer").args("{ device: string }"),
    OpInfo::read("router", "A router as OvrC has it: networks (address ranges), vlans, firewall, forwards, internet (never a password), auto_restart, and can_go_back: what can be put back. null: OvrC does not show it").args("{ device: string, again?: boolean }"),
    OpInfo::write("range_change", "Change the range of addresses a router hands out in a network (from and to), or the DNS servers it gives along (dns1, dns2; neither: its own): for a person only, who types the name of the router")
        .args("{ device: string, network: string, from?: string, to?: string, dns1?: string, dns2?: string }").quiet()
        .person(),
    OpInfo::write("vlan_change", "Change the name of a VLAN, or whether its devices reach the other networks: for a person only, who types the name of the router").args("{ device: string, vlan: number, name?: string, routing?: boolean }").quiet().person(),
    OpInfo::write("firewall_change", "Switch one thing of the firewall (what from router) on or off: for a person only, who types the name of the router").args("{ device: string, what: string, on: boolean, port?: number }").person(),
    OpInfo::write("forward_change", "Add a port forward, or switch one on, off or remove it (name and port from router): for a person only, who types the name of the router")
        .args("{ device: string, do: \"add\" | \"on\" | \"off\" | \"remove\", name: string, port: number, port_to?: number, inside?: number, address?: string, protocol?: string }").quiet()
        .person(),
    OpInfo::write("internet_change", "Change how a router goes to the internet: by DHCP or with a fixed address: for a person only, who types the name of the house. A wrong value cuts it off")
        .args("{ device: string, line?: number, dhcp: boolean, address?: string, mask?: string, gateway?: string, dns1?: string, dns2?: string }").quiet()
        .person(),
    OpInfo::write("auto_restart", "Switch the restart of a router by the clock on or off, at the time it has: for a person only").args("{ device: string, on: boolean }").person(),
    OpInfo::write("network_back", "Put one piece of a router, a device or a hub back as it was before the last change from this computer: for a person only")
        .args("{ device: string, what: \"reservations\" | \"ranges\" | \"vlans\" | \"firewall\" | \"forwards\" | \"internet\" | \"auto_restart\" | \"address\" | \"watch_ports\" | \"watch_vlans\" }")
        .person(),
    OpInfo::read("device_net", "The own network settings of a device and its clock, as OvrC reads them from it").args("{ device: string, again?: boolean }"),
    OpInfo::write("address_change", "Change the own address of a device: for a person only, who types its name. A wrong one loses the device; reserve is the safer way")
        .args("{ device: string, dhcp: boolean, address?: string, mask?: string, gateway?: string, dns1?: string, dns2?: string }").quiet()
        .person(),
    OpInfo::read("hub_care", "How the hub of a house is doing (load, memory, when it last looked), which ports and VLANs it looks at, how often it searches and tests, the content filter, and auto_claim: whether new devices are taken in by themselves").args("{ location: string, again?: boolean }"),
    OpInfo::write("hub_watch", "Ask the person whether the hub shall look at one more port or into one more VLAN, or with remove not any more. A change of the VLANs restarts the hub")
        .args("{ location: string, port?: number, name?: string, protocol?: \"HTTP\" | \"HTTPS\" | \"SSH\" | \"TELNET\" | \"RAW\", vlan?: number, address?: string, mask?: string, remove?: boolean }").quiet(),
    OpInfo::write("auto_claim", "Ask the person whether OvrC shall take new devices of a house in by itself").args("{ location: string, on: boolean }"),
    OpInfo::write("filter_change", "Ask the person whether to switch the content filter of a house on, with its level, or off").args("{ location: string, on: boolean, level?: \"BASIC\" | \"LIGHT\" | \"MEDIUM\" | \"STRICT\" }"),
    OpInfo::write("hub_clock", "Change how often the hub searches or tests (every, in seconds, one of may from hub_care) or which device does it: for a person only, who types the name of the house. OvrC does not say whether it costs anything")
        .args("{ location: string, what: \"search\" | \"speed\" | \"ping_house\" | \"ping_internet\", every?: number, by?: string }")
        .person(),
    // ---- power: the rest of a WattBox (`native/OVRC-FULL.md`, slice 7). What can switch an outlet with nobody there is for a person only.
    OpInfo::read("watt_care", "What a WattBox does by itself: restarts outlets when the addresses it pings do not answer (hosts, when, times), switches them by the clock (timers), its battery, voltage range, telnet, sensors, alarms and buttons. missing: what OvrC does not show for this model; can_go_back: what power_back can put back")
        .args("{ device: string, again?: boolean }"),
    OpInfo::read("hosts_try", "Do the addresses a WattBox pings answer it now? Works in the house, so only when somebody asks for it").args("{ device: string }"),
    OpInfo::read("sockets", "Everything in a house that gives power and can be switched through OvrC, in one list: the outlets of its WattBoxes (kind outlet, at: the number, for outlet_set) and the powered ports of its switches and routers (kind port, at: the key, for port_restart and port_power). by_name: only a person may, who types the name")
        .args("{ location: string, again?: boolean }"),
    OpInfo::write("outlets_restart", "Ask the person whether to restart several outlets of a WattBox, one after the other, at most 12. Never one the house needs to stay online").args("{ device: string, outlets: number[] }"),
    OpInfo::write("self_restart", "Let a WattBox restart outlets by itself, or not any more: for a person only, who types its name").args("{ device: string, on: boolean }").person(),
    OpInfo::write("self_restart_host", "An address the WattBox pings: a new one, another one under the same name, or remove. It is tried first. For a person only").args("{ device: string, name: string, host?: string, protocol?: \"TCP\" | \"UDP\", remove?: boolean }").person(),
    OpInfo::write("self_restart_rule", "When an outlet is restarted by itself: when all of these addresses (names) do not answer, any of them, or never. For a person only, who types the name of the WattBox")
        .args("{ device: string, outlet: number, when: \"all\" | \"any\" | \"never\", hosts?: string[] }")
        .person(),
    OpInfo::write("self_restart_times", "How a WattBox pings: every (1 to 30 minutes), wait (1 to 60 seconds), misses before a restart (1 to 10), tries (0 to 10 restarts, 0 without end). For a person only, who types its name")
        .args("{ device: string, every?: number, wait?: number, misses?: number, tries?: number }")
        .person(),
    OpInfo::write("timer_set", "An outlet by the clock of the WattBox: a new timer, or with timer (its number from watt_care) a change of one, or remove. days: 1 is Sunday; or date for once. For a person only, who types the name of the WattBox")
        .args("{ device: string, timer?: number, name?: string, do?: \"on\" | \"off\" | \"restart\", outlets?: number[], time?: string, days?: number[], date?: string, on?: boolean, remove?: boolean }")
        .person(),
    OpInfo::write("battery_change", "When an outlet goes off on battery (at: never, 25, 50, 75, none), or whether the WattBox tests its battery. For a person only").args("{ device: string, outlet?: number, at?: string, test?: boolean }").person(),
    OpInfo::write("battery_alarm", "Ask the person whether to switch the alarm of the battery on or off, or its sound").args("{ device: string, on?: boolean, muted?: boolean }"),
    OpInfo::write("voltage_range", "Ask the person whether to set the voltage range of a WattBox").args("{ device: string, range: \"normal\" | \"wide\" | \"generator\" }"),
    OpInfo::write("local_control", "Ask the person whether to open or close telnet, or the own web page, of a WattBox in the house. A Control4 driver may need it").args("{ device: string, what: \"telnet\" | \"page\", on: boolean }"),
    OpInfo::write("sensor_change", "Ask the person whether to name a temperature sensor of a WattBox, or to show C or F").args("{ device: string, sensor?: number, name?: string, units?: \"C\" | \"F\" }"),
    OpInfo::write("alarm_change", "An alarm of a WattBox: on or off, at how many degrees Celsius, or remove. It can switch outlets, so for a person only, who types the name of the WattBox").args("{ device: string, alarm: number, on?: boolean, degrees?: number, remove?: boolean }").person(),
    OpInfo::write("button_name", "Ask the person whether to name a button of a WattBox. What it does stays").args("{ device: string, button: string, name: string }"),
    OpInfo::write("button_empty", "Let a button of a WattBox do nothing any more: for a person only, who types the name of the WattBox").args("{ device: string, button: string }").person(),
    OpInfo::write("button_press", "Press a button of a WattBox from here: it does at once what it is set to do. For a person only, who types the name of the button").args("{ device: string, button: string }").person(),
    OpInfo::write("power_back", "Put one piece of a WattBox back as it was before the last change from this computer (what: hosts, host_times, timers, battery, battery_alarm, voltage, telnet, buttons, sensors or alarms): for a person only")
        .args("{ device: string, what: string }")
        .person(),
    // ---- the Wi-Fi of a house (`native/OVRC-FULL.md`, slice 6). Nothing changes there before `wifi_apply`.
    OpInfo::read("wifi", "The Wi-Fi of a house: networks, access points with their channels and what each can be set to, and waiting: what is changed in OvrC and not sent to the house yet. No password, and no guest networks").args("{ location: string, again?: boolean }"),
    OpInfo::read("wifi_net", "One network with its password, or without network the guest networks. A person only, and only when he asks for it").args("{ location: string, network?: string }").person(),
    OpInfo::write("wifi_radio", "Ask the person whether to change the channel (0: its own choice), the width or the power of one band of an access point, to values from wifi. It waits for Apply")
        .args("{ location: string, device: string, band: \"2.4\" | \"5\" | \"6\", channel?: string, width?: string, power?: string }"),
    OpInfo::write("wifi_radio_back", "Ask the person whether to set the radio that was changed last on this access point back. It waits for Apply").args("{ location: string, device: string }"),
    OpInfo::write("wifi_net_change", "Change a network: only what is given. It waits for Apply, and then everything on it can drop off. For a person only, who types its name")
        .args("{ location: string, network: string, name?: string, password_secret?: string, security?: string, on?: boolean, shown?: boolean, apart?: boolean, vlan?: number, bands?: string[], points?: string[] }")
        .person()
        .quiet(),
    OpInfo::write("wifi_net_new", "Make a network, or with guest a guest network with its own addresses. It waits for Apply. For a person only, who types its name")
        .args("{ location: string, name: string, password_secret?: string, security: string, bands: string[], points: string[], shown?: boolean, apart?: boolean, vlan?: number, guest?: { gateway: string, mask: string, from: string, to: string } }")
        .person()
        .quiet(),
    OpInfo::write("wifi_net_delete", "Delete a network. It waits for Apply. For a person only, who types its name").args("{ location: string, network: string }").person(),
    OpInfo::write("wifi_net_back", "Put the network that was changed or deleted last from this computer back, with its old password. It waits for Apply. For a person only").args("{ location: string }").person(),
    OpInfo::write("wifi_apply", "Send everything that waits to the access points of a house. The Wi-Fi is gone for about a minute. For a person only, who types the name of the house").args("{ location: string }").person(),
    OpInfo::write("wifi_best", "Ask the person whether OvrC shall look for the best channels of a house now").args("{ location: string }"),
    OpInfo::write("wifi_share", "Show one network with its password in the Control4 app and on the touch screens of the house. For a person only").args("{ location: string, network: string }").person(),
    OpInfo::read("wifi_groups", "The groups of phones and tablets the owner made in his OvrC app, and whether they are paused. A person only").args("{ location: string }").person(),
    OpInfo::write("wifi_group_pause", "Pause the Wi-Fi of such a group, or let it again. For a person only").args("{ location: string, group: string, on: boolean }").person(),
    // ---- Control of a house (`native/OVRC-FULL.md`, slice 8).
    OpInfo::read("control", "What OvrC knows about a Control4 controller: Director, version, HDMI control, how many Zigbee and Z-Wave devices, whether it waits for a sync, and which commands can be run on it").args("{ device: string, again?: boolean }"),
    OpInfo::read("routines", "The routines of a controller, OvrC's gallery of ready ones, and what ran lately").args("{ device: string, again?: boolean }"),
    OpInfo::read("routine", "One routine with its settings. Never a password in it").args("{ device: string, routine: string }"),
    OpInfo::write("routine_add", "Ask the person whether to put a routine out of the gallery (file from routines) on a controller").args("{ device: string, file: string }"),
    OpInfo::write("routine_change", "Ask the person whether to rename a routine, or switch it on or off").args("{ device: string, routine: string, name?: string, on?: boolean }"),
    OpInfo::write("routine_set", "Ask the person whether to change one setting of a routine (object from routine), or without value press its button").args("{ device: string, routine: string, object: string, value?: string | number | boolean | string[] }").quiet(),
    OpInfo::write("routine_delete", "Delete a routine: for a person only, who types its name").args("{ device: string, routine: string }").person(),
    OpInfo::write("cec_set", "Ask the person whether to switch HDMI control (CEC) of a controller on or off").args("{ device: string, on: boolean }"),
    OpInfo::read("programs", "The programs that run on a controller: on or off, and how much each writes down").args("{ device: string, again?: boolean }"),
    OpInfo::read("program_log", "What one program of a controller wrote down lately").args("{ device: string, program: string }").quiet(),
    OpInfo::write("program_set", "Ask the person whether to start or stop a program of a controller. Director can only be stopped by a person, with director_stop").args("{ device: string, program: string, on: boolean }"),
    OpInfo::write("director_stop", "Stop Director: then the whole house stands still. For a person only, who types its name").args("{ device: string, program: string }").person(),
    OpInfo::write("program_log_level", "Ask the person whether to change how much a program writes down: default, trace, debug, info, warning, error or fatal").args("{ device: string, program: string, level: string }"),
    OpInfo::write("controller_check_in", "Ask the person whether to let a controller report to OvrC now").args("{ device: string }"),
    OpInfo::write("controller_sync", "Ask the person whether to let OvrC read the project of a controller again").args("{ device: string }"),
    OpInfo::write("controller_logs", "Let OvrC collect all logs of a controller and mail a link to the person. For a person only, who types the name of the controller").args("{ device: string }").person(),
    OpInfo::write("controller_command", "Run one command that only looks (from control) on a controller, and show what it says. For a person only").args("{ device: string, command: string, about?: string }").person(),
    OpInfo::read("cloud_backups", "The cloud backups of a house, when the last one was made, and their clock").args("{ location: string, again?: boolean }"),
    OpInfo::write("cloud_backup_now", "Ask the person whether to make a cloud backup now. with: personal, media, announcements, wallpaper, screensaver, cover_art").args("{ location: string, with?: string[] }"),
    OpInfo::write("cloud_backup_clock", "Ask the person whether to change when cloud backups are made: only what is given").args("{ location: string, on?: boolean, days?: string[], hour?: number, with?: string[] }"),
    OpInfo::write("cloud_backup_restore", "Bring a cloud backup back over the running project. Only while the program is connected to this controller and has a complete backup of today from the last hour. For a person only, who types the name of the house").args("{ location: string, backup: string }").person(),
    OpInfo::read("room_setup", "The rooms OvrC has of a house, what is in them, and which rooms of the open project are missing there").args("{ location: string, again?: boolean }"),
    OpInfo::write("room_add", "Ask the person whether to make a room in OvrC").args("{ location: string, name: string }"),
    OpInfo::write("room_rename", "Ask the person whether to rename a room in OvrC").args("{ location: string, room: string, name: string }"),
    OpInfo::write("room_delete", "Delete a room in OvrC. For a person only, who types its name").args("{ location: string, room: string }").person(),
    OpInfo::write("rooms_take", "Ask the person whether to make the rooms of the open project in OvrC that are missing there; rooms: only these").args("{ location: string, rooms?: string[] }"),
    // ---- cameras and recorders (`native/OVRC-FULL.md`, slice 9).
    OpInfo::read("cameras", "The cameras and recorders of a house, and whether they were handed over to the owner").args("{ location: string, again?: boolean }"),
    OpInfo::read("camera", "The pages of a camera or a recorder: page and title").args("{ device: string }"),
    OpInfo::read("camera_page", "One page of a camera or a recorder: every setting it has, its value, and what it can be").args("{ device: string, page: string, again?: boolean }"),
    OpInfo::write("camera_set", "Ask the person whether to change settings on one page of a camera or a recorder. set: keys and new values, from camera_page").args("{ device: string, page: string, set: object }"),
    OpInfo::write("camera_messages", "Change which cameras send messages to the owner's phone. For a person only").args("{ device: string, set: object }").person(),
    OpInfo::write("camera_back", "Ask the person whether to put a page back as it was before the last change from this computer").args("{ device: string, page: string }"),
    OpInfo::write("camera_picture_reset", "Ask the person whether to set the picture of a camera back to how it came from the factory").args("{ device: string }"),
    OpInfo::read("camera_picture", "One still picture of a camera, or of a channel of a recorder. It is not kept. For a person only").args("{ device: string, channel?: number }").person().quiet(),
    OpInfo::read("camera_ptz", "What a turning camera can do: places, paths, tours, and what it does by the clock").args("{ device: string, again?: boolean }"),
    OpInfo::write("camera_move", "Ask the person whether to turn or zoom a camera for a moment. ms: 100 to 5000. It is stopped again").args("{ device: string, to: string, ms?: number, speed?: number }"),
    OpInfo::write("camera_do", "Ask the person whether to let a turning camera go somewhere, or to change its places, paths and tours. what: spot_go, spot_save, spot_here, spot_name, path_go, path_stop, path_set, tour_go, tour_stop, tour_start, tour_save, tour_cancel, row_go, row_stop, row_put, tasks_on, tasks_set or follow_home").args("{ device: string, what: string, number?: number, name?: string, stops?: { spot: number, seconds: number }[], place?: number, path?: number, tasks?: { from: string, to: string, do: string, number?: number }[], on?: boolean }").quiet(),
    OpInfo::write("camera_delete", "Delete a place, a path, a tour, the row or the clock of a turning camera (what: spot, path, tour, row, tasks). For a person only, who types the name of the camera").args("{ device: string, what: string, number?: number }").person().quiet(),
    OpInfo::write("camera_siren", "Ask the person whether to try the siren of a camera once, or to stop it").args("{ device: string, on: boolean }"),
    OpInfo::read("recorder", "A recorder: its cameras, disks, RAID and ports. For a camera: its card").args("{ device: string, again?: boolean }"),
    OpInfo::write("camera_name", "Ask the person whether to rename a camera of a recorder").args("{ device: string, channel: number, name: string }"),
    OpInfo::write("recorder_erase", "Erase a disk of a recorder, or the card of a camera, with every recording on it. For a person only, who types its name").args("{ device: string, disk?: string }").person(),
    OpInfo::write("recorder_raid", "Switch the RAID of a recorder on or off: it restarts. For a person only, who types its name").args("{ device: string, on: boolean }").person(),
    OpInfo::write("recorder_raid_new", "Make disks of a recorder into one RAID (kind: 0, 1, 5, 6 or 10). Everything on them is lost. For a person only, who types its name").args("{ device: string, name: string, kind: string, disks: number[] }").person(),
    OpInfo::write("recorder_raid_delete", "Delete a RAID with every recording on it. For a person only, who types the name of the recorder").args("{ device: string, raid: string }").person(),
    OpInfo::read("bridge_areas", "The watched areas of one camera of a bridge, or with area what the bridge looks for in it").args("{ device: string, stream?: number, area?: number, again?: boolean }"),
    OpInfo::write("bridge_area", "Ask the person whether to change a watched area of a bridge. set: name, points (x and y from 0 to 1), people, cars, animals, package_came, package_went").args("{ device: string, stream: number, area: number, set: object }"),
    OpInfo::read("recorder_sign_in", "The support sign-ins of a recorder or camera. Shown once and kept nowhere. For a person only, never for an AI").args("{ device: string }").person().quiet(),
    OpInfo::write("recorder_users", "Make the first users on a recorder or camera, or with again (admin, control4, onvif) set one of them again. For a person only, who types its name").args("{ device: string, again?: string }").person(),
    OpInfo::write("cameras_hand_over", "Hand the cameras of a house over to the owner: then the dealer does not see them any more. For a person only, who types the name of the house").args("{ location: string }").person(),
    OpInfo::write("cameras_ask_access", "Ask the owner by mail for access to his cameras. how_long: 12h, 24h, 48h or PERMANENT ACCESS. For a person only, who types the name of the house").args("{ location: string, how_long: string }").person(),
    OpInfo::read("av", "The amplifiers, music mixers, MoIP systems and SunBrite TVs of a house").args("{ location: string, again?: boolean }"),
    OpInfo::read("av_device", "One amplifier, mixer, MoIP system or TV: its pages, and what was changed on it last from this computer").args("{ device: string }"),
    OpInfo::read("av_page", "One page of it: its rooms, inputs, sources and so on, each with its settings, what they are and what they can be. item: the one that is opened, when the answer says closed").args("{ device: string, page: string, item?: string, again?: boolean }"),
    OpInfo::write("av_set", "Ask the person whether to change one setting. page, item, key and value as av_page has them").args("{ device: string, page: string, item: string, key: string, value: any }"),
    OpInfo::write("av_set_own", "The same for a setting that can harm something or that decides for the whole house. For a person only").args("{ device: string, page: string, item: string, key: string, value: any }").person(),
    OpInfo::write("av_back", "Ask the person whether to put the setting back that was changed last from this computer").args("{ device: string }"),
    OpInfo::write("av_do", "Ask the person whether to do what a page offers: start a scene, play or stop a message, the test tone for 4 seconds, teach a button. do: from av_page").args("{ device: string, page: string, item: string, do: string }"),
    OpInfo::write("av_delete", "Delete a scene, a message, a sound file or a rule of a mixer, or a video wall. For a person only, who types its name").args("{ device: string, page: string, item: string, do: string }").person().destroys("a scene, a message, a sound file or a rule of a mixer, or a video wall"),
    OpInfo::write("av_wall_new", "Ask the person whether to make a video wall of TVs. tvs: their numbers, from left to right and down").args("{ device: string, name: string, tvs: number[], wide: number, high: number }"),
    OpInfo::write("av_profile_new", "Ask the person whether to make a new sound profile as a copy of one").args("{ device: string, name: string, from: string }"),
    OpInfo::write("av_message_new", "Ask the person whether to make a new announcement of a music mixer from a sound file that is on it. file: its number, from av_page messages (file:5 is 5). zones: the numbers of the zones that play it").args("{ device: string, name: string, file: number, zones: number[] }"),
    OpInfo::write("av_sound_new", "Put a sound file on a music mixer, for announcements: a WAV of 1 MB at most, 48 or 96 kHz, 16, 24 or 32 bit. For a person only").args("{ device: string, file: string }").person(),
    OpInfo::read("av_picture", "What a MoIP source shows at this moment, once. For a person only").args("{ device: string, source: number }").person().quiet(),
    OpInfo::read("av_secrets", "The sign-in and the network key of a music mixer. Shown once and kept nowhere. For a person only, never for an AI").args("{ device: string }").person().quiet(),
    OpInfo::write("av_sign_in_set", "Change the sign-in of a music mixer itself. For a person only, who types its name").args("{ device: string, user: string, password_secret: string }").person(),
    OpInfo::write("av_key_set", "Change the network key of a music mixer. house: keep it for the whole house. For a person only, who types its name").args("{ device: string, key_secret: string, house?: boolean }").person(),
    OpInfo::read("client", "Who of a customer has the OvrC app, and which locations and cameras he sees in it").args("{ customer: string, again?: boolean }"),
    OpInfo::read("client_page", "The buttons a customer has in his app for one house, what each device can do, and what was pressed").args("{ location: string, again?: boolean }"),
    OpInfo::write("client_invite", "Invite somebody to the OvrC app of a customer. OvrC mails him. For a person only, who types the address").args("{ customer: string, email: string, all?: boolean, locations?: string[], cameras?: boolean }").person().quiet(),
    OpInfo::write("client_invite_again", "Send that invitation once more. For a person only, who types the address").args("{ customer: string, person: string }").person(),
    OpInfo::write("client_reach", "Change which locations somebody sees in the app, and whether with the cameras. For a person only").args("{ customer: string, person: string, all?: boolean, locations?: string[], cameras?: boolean }").person(),
    OpInfo::write("client_change", "Another name for somebody with the app, or close it for him (on: false). For a person only").args("{ customer: string, person: string, name?: string, on?: boolean }").person().quiet(),
    OpInfo::write("client_delete", "Take the app away from somebody. For a person only, who types the name").args("{ customer: string, person: string }").person().destroys("the OvrC app of somebody"),
    OpInfo::write("client_buttons", "Ask the person whether to show or hide the buttons in the app of a customer").args("{ customer: string, on: boolean }"),
    OpInfo::write("button_new", "Ask the person whether to give the customer a button that restarts things. steps: 1 to 5, each with a device and what it does, from client_page. rest: seconds until it can be pressed again").args("{ location: string, name: string, icon?: string, rest?: number, steps: { device: string, do: string, wait?: number, outlets?: number[], ports?: number[] }[] }"),
    OpInfo::write("button_change", "Ask the person whether to change such a button: the same fields, all of them").args("{ location: string, button: string, name: string, icon?: string, rest?: number, steps: object[] }"),
    OpInfo::write("button_place", "Ask the person whether to put a button at another place").args("{ location: string, button: string, place: number }"),
    OpInfo::write("button_delete", "Delete a button of a customer. For a person only, who types its name").args("{ location: string, button: string }").person().destroys("a button in the app of a customer"),
    OpInfo::write("button_run", "Press the button of a customer now: it restarts things for real. For a person only").args("{ location: string, button: string }").person(),
    OpInfo::read("plan", "The paid plan of a system, old ones, and how far the move to a newer one is").args("{ location: string, again?: boolean }"),
    OpInfo::write("plan_new", "Move a system from an old plan to a newer one. It can cost money, and OvrC writes to the customer. For a person only, who types the name of the house. plan: C4-ASSIST or C4-ASSIST-PREMIUM as a ready-made choice").args("{ location: string, plan?: string, no_assist?: boolean }").person(),
    OpInfo::write("plan_mail_again", "Send the customer the mail about that once more. For a person only, who types the name of the house").args("{ location: string }").person(),
    OpInfo::write("plan_four", "Move a system to the plan for Control4 X4. It can cost money. For a person only, who types the name of the house").args("{ location: string, plan?: string }").person(),
    OpInfo::write("customer_data", "Ask OvrC for all data it keeps about a customer. For a person only, who types his name").args("{ customer: string }").person(),
    OpInfo::read("people", "The people of your OvrC company and their groups: who may do what, and which customers a group reaches").args("{ again?: boolean }"),
    OpInfo::read("group_reach", "Which locations these groups reach, as OvrC works it out. Only when somebody asks for it").args("{ groups: string[] }"),
    OpInfo::write("group_new", "Make a group. people: ids; admin, delete, cameras, firmware: what it may; all, customers, locations: what it reaches. For a person only, who types its name").args("{ name: string, about?: string, people?: string[], admin?: boolean, delete?: boolean, cameras?: boolean, firmware?: boolean, all?: boolean, customers?: string[], locations?: string[] }").person(),
    OpInfo::write("group_change", "Change a group: only the fields that are different. For a person only, who types its name").args("{ group: string, name?: string, about?: string, people?: string[], admin?: boolean, delete?: boolean, cameras?: boolean, firmware?: boolean, all?: boolean, customers?: string[], locations?: string[] }").person(),
    OpInfo::write("group_delete", "Delete a group. For a person only, who types its name").args("{ group: string }").person().destroys("a group of your OvrC company"),
    OpInfo::read("colleague_free", "Is an address free for a new colleague? For a person only").args("{ email: string }").person().quiet(),
    OpInfo::read("colleague_link", "The link with which a colleague opens his account. Shown once. For a person only, never for an AI").args("{ email: string }").person().quiet(),
    OpInfo::write("colleague_change", "Change the name of a colleague. For a person only").args("{ person: string, first: string, last: string }").person().quiet(),
    OpInfo::write("colleague_mail_again", "Send a colleague the invitation to your company once more. For a person only, who types the address").args("{ person: string }").person(),
    OpInfo::write("colleague_delete", "Take a colleague out of your OvrC company. For a person only, who types the name").args("{ person: string }").person().destroys("a colleague in your OvrC company"),
    OpInfo::write("company_owner", "Give your OvrC company to somebody else. Only he can give it back. For a person only, who types the name").args("{ person: string, groups?: string[] }").person(),
    OpInfo::write("dealer_link", "Link a Control4 dealer sign-in to your OvrC company. For a person only, who types the user name").args("{ user: string, password_secret: string }").person().quiet(),
    OpInfo::write("dealer_unlink", "Take a Control4 dealer sign-in out of your OvrC company. For a person only, who types the user name").args("{ user: string }").person().quiet(),
    OpInfo::read("my_settings", "What OvrC tells you about and how, and the messages it shows you").args("{ again?: boolean }"),
    OpInfo::write("my_settings_set", "Ask the person whether to change what OvrC tells him about").args("{ on?: boolean, back?: boolean, gone?: boolean, weak?: boolean, mail?: boolean, app?: boolean }"),
    OpInfo::write("banner_seen", "Ask the person whether to put a message of OvrC away for good").args("{ banner: string }"),
    OpInfo::read("password_good", "Would OvrC take this password? For a person only").args("{ password_secret: string }").person().quiet(),
    OpInfo::write("password_change", "Change your OvrC password. For a person only, who types the address of the sign-in").args("{ old_secret: string, new_secret: string }").person().quiet(),
    OpInfo::write("password_lost", "Let OvrC mail a link for a new password. Works without a sign-in. For a person only").args("{ email: string }").person().quiet(),
    OpInfo::write("password_new", "Set the new password with the link out of that mail. For a person only").args("{ link_secret: string, new_secret: string }").person().quiet(),
    OpInfo::write("code_sure", "Confirm the settings of your second step with a code. For a person only").args("{ code_secret: string }").person().quiet(),
    OpInfo::read("terms", "OvrC's terms and what it does with your data, in words. wants_yes: a sign-in waits for it"),
    OpInfo::write("terms_accept", "Accept the terms that were shown, with their numbers, so that a sign-in goes on. For a person only").args("{ terms: string, privacy: string }").person(),
    OpInfo::read("company_page", "Your company as your customers see it: name, logo, help lines").args("{ again?: boolean }"),
    OpInfo::write("company_change", "Change the name of your company or its help lines. For a person only. help1 and help2: phone, ext and mail").args("{ name?: string, contact?: string, help1?: object, help2?: object }").person().quiet(),
    OpInfo::write("company_logo", "Another logo for your company: a PNG or JPEG file of 2 MB at most. For a person only").args("{ file: string }").person(),
    OpInfo::write("company_logo_delete", "Take the logo of your company away. For a person only").person().destroys("the logo of your company in OvrC"),
    OpInfo::read("reports", "What OvrC counted in one month: plans, tickets, systems. plan: Connect, Assist or Premium").args("{ plan?: string, month: number, year: number, again?: boolean }"),
    OpInfo::read("report_file", "Let OvrC make the report of one system for a month, and where it lies. For a person only").args("{ system: string, month: number, year: number }").person().quiet(),
    OpInfo::read("house_links", "The links kept with a house: drawings, photos, manuals").args("{ location: string, again?: boolean }"),
    OpInfo::write("house_link_set", "Ask the person whether to add a link to a house, or with link to change one").args("{ location: string, link?: string, name?: string, url?: string, favorite?: boolean }"),
    OpInfo::write("house_link_delete", "Delete a link of a house. For a person only, who types its name").args("{ location: string, link: string }").person().destroys("a link of a house"),
    OpInfo::read("bulbs", "The groups of light bulbs OvrC knows in a house").args("{ location: string, again?: boolean }"),
    OpInfo::write("bulb_flash", "Ask the person whether to let a group of lights blink for 40 seconds").args("{ location: string, group: string }"),
    OpInfo::read("lynk", "What a Lynk speaker says about itself, its network and its music services").args("{ device: string, again?: boolean }"),
    OpInfo::write("lynk_set", "Ask the person whether to change the name of a Lynk speaker or the port of its page").args("{ device: string, name?: string, port?: number }"),
    OpInfo::read("lutron", "Is a Lutron bridge paired?").args("{ device: string, again?: boolean }"),
    OpInfo::write("lutron_remote", "Open a Lutron bridge for the Lutron app from anywhere, and show the code. For a person only, who types its name").args("{ device: string }").person(),
    OpInfo::read("takeover_advice", "Which road takes a system over: on site, from anywhere, only the new homeowner, or nothing to do. Answers with the road, why, and its steps. Asks nobody")
        .args("{ mine: boolean, new_owner: boolean, control4: boolean, customer_can?: boolean }")
        .example(r#"{"mine":false,"new_owner":false,"control4":true,"customer_can":false}"#),
    OpInfo::read("takeover_ready", "What has to be right before a takeover: the OvrC company (company_name: exactly as OvrC writes it, which is what a customer has to type), the Control4 certification, and with a job whether its Pro device is in the temporary location, online, up to date and idle")
        .args("{ job?: string }"),
    OpInfo::read("takeover_state", "How far a takeover is: place, device, ready, searching, found (with the locations, how many of their devices were found, and which can be chosen: 30 percent at least), moved (the search itself put the gear into the temporary location), nothing, unclear, finished. Without job: all that are remembered on this computer. Only reads")
        .args("{ job?: string }")
        .quiet(),
    OpInfo::write("takeover_use", "Take a location you already have as the place for your Pro device, instead of a new temporary customer. Only remembered on this computer, nothing is sent")
        .args("{ location: string }")
        .local(),
    OpInfo::write("takeover_forget", "Forget a takeover on this computer. Nothing is sent, and nothing changes in OvrC").args("{ job: string }").local().person(),
    OpInfo::write("takeover_start", "Ask the person whether the search of the house may start (the first of two questions, he types the customer's name). It may already move devices, and it cannot be undone. Nobody on our side has sent it before")
        .args("{ job: string }"),
    OpInfo::write("takeover_finish", "Ask the person whether the chosen location shall become his (the second question, he types its name). The other dealer loses it; it cannot be undone. Only a location with 30 percent of its devices found. Nobody on our side has sent it before")
        .args("{ job: string, location: string }"),
    OpInfo::write("takeover_cleanup", "Ask the person for one step of tidying up after a takeover, in this order: device (the Pro device goes to the inventory), scan (search once with the Pro device that stays), location and customer (the temporary ones, only when they are empty)")
        .args("{ job: string, do: \"device\" | \"scan\" | \"location\" | \"customer\" }"),
    OpInfo::write("customer_new", "Ask the person whether to make a customer with his first location. temporary: true makes the place for a takeover, without any email, and answers with the job")
        .args("{ first: string, last: string, business?: string, display?: string, email?: string, phone?: string, temporary?: boolean, place: { name: string, address1?: string, address2?: string, city?: string, state?: string, postal?: string, country: string, country_code: string, timezone: string, lat?: number, lng?: number, commercial?: boolean, isp?: string, job_code?: string, notify?: boolean } }")
        .quiet(),
    OpInfo::write("location_new", "Ask the person whether to make one more location for a customer").args("{ customer: string, place: object }").quiet(),
    OpInfo::write("location_scan", "Ask the person whether the hub of a location shall look over the network once").args("{ location: string }"),
    OpInfo::write("location_delete", "Ask the person whether to delete a location. When it is the only one of its customer, the customer goes with it, as on OvrC's page. Only one without devices and without a registered controller, read just before, and never one that was taken over")
        .args("{ location: string }")
        .destroys("The location in OvrC"),
    OpInfo::write("customer_delete", "Ask the person whether to delete a customer. Only one who has no location, or a single one that is empty, read just before").args("{ customer: string }").destroys("The customer in OvrC"),
    OpInfo::read("inventory", "The devices in your own OvrC inventory; pro: it can be the Pro device of a takeover"),
    // A MAC address and a serial number stay out of the log.
    OpInfo::read("hub_find", "What OvrC knows of a device by its MAC address: free, in your inventory, at one of your customers, or somebody else's; and how to prove that it is yours. Without job and location it looks for the inventory")
        .args("{ mac: string, job?: string, location?: string }")
        .quiet(),
    OpInfo::read("hub_button", "Was the ID button of the controller pressed? Ask every 3 seconds").args("{ mac: string, attempt: string }").quiet(),
    OpInfo::write("hub_claim", "Ask the person whether to put a device of his into the location of a takeover (job) or another one: out of the inventory, or proved with the number on its label or its ID button. Never by force")
        .args("{ mac: string, job?: string, location?: string, number?: string, attempt?: string, name?: string }")
        .quiet(),
    OpInfo::write("device_move", "Ask the person whether to move one device to another location of his, or without location to his inventory. Not a registered controller").args("{ device: string, location?: string }"),
    OpInfo::read("other_devices", "Devices OvrC sees in a location that are claimed somewhere else. Only shows them").args("{ location: string }"),
    OpInfo::read("pending", "The customers who chose you as their dealer at Control4 and wait for your answer").quiet(),
    OpInfo::write("pending_accept", "Ask the person whether to accept a customer who chose him: as a new customer, or with customer into one he has")
        .args("{ who: string, customer?: string, first?: string, last?: string, display?: string, notify?: boolean }")
        .quiet(),
    OpInfo::write("pending_deny", "Ask the person whether to say no to a customer who chose him (he types the name). The customer gets a mail and has to choose another dealer").args("{ who: string }").quiet(),
    OpInfo::read("account_needs", "What Control4 still wants for one location, or for all accounts, each in plain words, with what puts it right").args("{ location?: string }").quiet(),
    OpInfo::write("account_resolve", "Ask the person whether OvrC shall put one of these needs right. Only the four kinds OvrC does by itself").args("{ location?: string, account?: string, type: string }"),
    OpInfo::write("unregister", "Ask the person whether to take a controller off its Control4 account (he types its name). Remote access ends until it is registered again; the project stays")
        .args("{ device: string, location: string }"),
    OpInfo::write("register_new", "Ask the person whether to register a controller to a NEW Control4 account in the customer's name: OvrC makes the account while it registers, there is no other call for one. Never seen to work yet, so until it has once it is refused for a controller with a project. Also refused without a whole address, or when a free account with this name is there (another: true makes a second one). Ask register_state afterwards")
        .args("{ device: string, location: string, another?: boolean }"),
    OpInfo::write("account_move", "Ask the person whether to take a registered controller off its Control4 account and at once register it to another one, or without account to the same one again (he types its name). Remote access is off in between; the project stays. Needs the controller connected on the house's own network and a backup from the last hour. Ask register_state afterwards")
        .args("{ device: string, location: string, account?: string }"),
    // ---- a new job from nothing (`native/OVRC-FULL.md`, slice 1): what a customer and a location are, and the state of a new controller.
    OpInfo::read("customer_details", "What OvrC has about one customer: names, business, email, phone, his locations. shared: he belongs to another dealer").args("{ customer: string }").quiet(),
    OpInfo::write("customer_change", "Ask the person whether to change a customer's names, business, email or phone. Only what is given changes, an empty text empties it. The whole record is read, sent back and read again")
        .args("{ customer: string, first?: string, last?: string, business?: string, display?: string, email?: string, phone?: string }")
        .quiet(),
    OpInfo::read("location_details", "What OvrC has about one location: address, time zone, provider, job number, home or business. missing: what registering a controller there still needs").args("{ location: string }").quiet(),
    OpInfo::write("location_change", "Ask the person whether to change a location. place has only the fields that change, named as in location_details. The whole record is read, sent back and read again")
        .args("{ location: string, place: object }")
        .quiet(),
    OpInfo::read("map_find", "The place on the map, which registering a controller needs: link opens a map at this address, and pasted takes what was copied there (the two numbers, or the address of the page) and gives lat and lng. Asks nobody")
        .args("{ address1?: string, city?: string, state?: string, postal?: string, country?: string, pasted?: string }")
        .quiet(),
    OpInfo::read("place_find", "The time zone of an address, and the middle of its postal code or town on the map, worked out inside the program. What names the house most closely wins: lat and lng, then postal, then city with state, then the state alone. sure false: a part of that state has another time zone. exact false: lat and lng are the middle of the town and not the house. Asks nobody")
        .args("{ country?: string, city?: string, state?: string, postal?: string, lat?: number, lng?: number }")
        .example(r#"{"postal":"33556"}"#)
        .quiet(),
    OpInfo::read("timezones", "The time zones OvrC knows, for a location"),
    OpInfo::read("providers", "The internet providers OvrC knows, for the field isp of a location").args("{ search?: string }"),
    OpInfo::read("director_state", "Is the Director of a controller running, asked now. on is null while it starts or when OvrC does not say").args("{ device: string, location: string }").quiet(),
    OpInfo::write("director_on", "Ask the person whether to switch the Director of a controller on. Does not clear a project. Never seen to work: an EA-1 with OS 3.4.3 refused it. Ask director_state afterwards").args("{ device: string, location: string }"),
    OpInfo::read("box_state", "Is a controller fresh out of the box: does its project have rooms, devices or agents. Counted by the program itself, so it has to be connected to this controller; empty is null when nobody knows. It also shows the question for clearing it, but nothing here clears: that call is refused")
        .args("{ device: string, location: string }"),
    OpInfo::read("account_list", "All Control4 accounts OvrC lists for the dealer, with their location, controller and what is still to do; needs no dealer code. To register to one take accounts: its numbers are the ones that go with a registration")
        .args("{ search?: string }")
        .quiet(),
    OpInfo::read("handoff_state", "Has the homeowner his Control4 account: not sent, invited, run out, done; and what can be done").args("{ location: string }"),
    OpInfo::write("handoff_send", "Ask the person whether to send the invitation to the homeowner (the address stands in the question). Control4 mails him").args("{ location: string, email: string, no_assist?: boolean, preselect?: \"C4-ASSIST\" | \"C4-ASSIST-PREMIUM\" }").quiet(),
    OpInfo::write("handoff_cancel", "Ask the person whether to withdraw an invitation that was not answered").args("{ location: string }"),
];

/// How long the yes to a registration is good.
const YES: Duration = Duration::from_secs(120);
/// How long a question stands open for the person. Everything in it is read again before anything goes out.
const OPEN: Duration = Duration::from_secs(600);
/// An answer that comes later than that, but not later than this, gets the question anew.
const LATE: Duration = Duration::from_secs(3600);

/// A registration that was looked at and may be said yes to once.
struct Yes {
    about: String,
    says: String,
    until: Instant,
}

/// A question that waits for the person.
#[derive(Clone)]
struct Question {
    /// Its number. No secret: it opens nothing for an AI, because [`Desk::answer`] is for a person only.
    ask: String,
    /// The name of the device or the outlet.
    name: String,
    says: String,
    warnings: Vec<String>,
    /// The person has to type this name.
    typed: Option<String>,
    todo: power::Todo,
    until: Instant,
}
impl Question {
    fn told(&self) -> Value {
        if let power::Todo::Takeover(t) = &self.todo {
            let mut v = json!({ "ask": self.ask, "op": t.op(), "device": null, "outlet": null, "do": null, "name": self.name, "says": self.says, "warnings": self.warnings, "type": self.typed });
            for (k, x) in t.ids() {
                v[k] = json!(x);
            }
            return v;
        }
        let (op, device, outlet, to) = match &self.todo {
            power::Todo::Takeover(_) => unreachable!("above"),
            power::Todo::Restart(d) => ("restart", d, None, None),
            power::Todo::Outlet { device, outlet, to, person } => (if *person { "outlet_network" } else { "outlet_set" }, device, Some(outlet), Some(to.key())),
        };
        json!({ "ask": self.ask, "op": op, "device": device.as_str(), "outlet": outlet, "do": to, "name": self.name, "says": self.says, "warnings": self.warnings, "type": self.typed })
    }
}

/// A registration that was sent from here.
#[derive(Clone)]
struct Sent {
    when: Instant,
    /// Milliseconds since 1970.
    at: u64,
    /// The account that was picked.
    account: String,
    /// By the register call alone, not by "Register again".
    plain: bool,
    /// It was taken off one account for another: "registered" alone does not say to which.
    moved: bool,
}

/// What lasts between two calls.
pub(crate) struct Engine {
    way: Way,
    store: store::Store,
    account: Mutex<account::Account>,
    /// One look into the store at a time.
    waking: tokio::sync::Mutex<()>,
    /// One sign-in at a time. Whoever needs one waits here.
    signing: tokio::sync::Mutex<()>,
    /// The program signs in again by itself right now.
    busy_signing: AtomicBool,
    /// By its word. A second look does not take the word of the first away: it may be another one's.
    yes: Mutex<HashMap<String, Yes>>,
    questions: Mutex<Vec<Question>>,
    /// Devices with a change on its way.
    busy: Mutex<HashSet<String>>,
    /// Restarted lately: when, and was it seen gone.
    restarted: Mutex<HashMap<String, (Instant, bool)>>,
    registered: Mutex<HashMap<String, Sent>>,
    /// OvrC answered "already registered" for this controller and this account.
    already: Mutex<HashMap<(String, String), Instant>>,
    /// The sign-in for which OvrC was asked for the dealer code already.
    code_asked: Mutex<Option<u64>>,
    /// Locations already gone through while looking for this house, by controller.
    looked: Mutex<HashMap<String, HashSet<String>>>,
    /// What belongs to taking a system over and does not outlast the program.
    takeover: Mutex<takeover::Memory>,
    #[cfg(any(test, feature = "testing"))]
    pretend: Mutex<testing::Pretend>,
    /// The program runs with the stand-in behind it (`testing/run.rs`).
    #[cfg(any(test, feature = "testing"))]
    run: Option<Arc<testing::run::Run>>,
}

impl Engine {
    fn new(way: Way, store: store::Store) -> Engine {
        Engine {
            way,
            store,
            account: Mutex::default(),
            waking: tokio::sync::Mutex::default(),
            signing: tokio::sync::Mutex::default(),
            busy_signing: AtomicBool::new(false),
            yes: Mutex::default(),
            questions: Mutex::default(),
            busy: Mutex::default(),
            restarted: Mutex::default(),
            registered: Mutex::default(),
            already: Mutex::default(),
            code_asked: Mutex::default(),
            looked: Mutex::default(),
            takeover: Mutex::default(),
            #[cfg(any(test, feature = "testing"))]
            pretend: Mutex::default(),
            #[cfg(any(test, feature = "testing"))]
            run: None,
        }
    }

    /// One engine for each data folder: the program has one, and every test its own.
    fn all() -> &'static Mutex<HashMap<PathBuf, Arc<Engine>>> {
        static ALL: OnceLock<Mutex<HashMap<PathBuf, Arc<Engine>>>> = OnceLock::new();
        ALL.get_or_init(Mutex::default)
    }

    fn of(ctx: &Ctx) -> Arc<Engine> {
        let dir = &ctx.config().data_dir;
        Engine::all()
            .lock()
            .unwrap()
            .entry(dir.clone())
            .or_insert_with(|| {
                #[cfg(not(any(test, feature = "testing")))]
                let vault = {
                    // An earlier build kept the sign-in in a file. Never read, only taken away.
                    let dir = c4_ctx::c4_core::place::own_settings().unwrap_or_else(c4_ctx::c4_core::cloud::config_dir);
                    let _ = std::fs::remove_file(dir.join("ovrc.json"));
                    store::Best::new(dir.join("kept"))
                };
                #[cfg(any(test, feature = "testing"))]
                if let Some(e) = testing::run::engine() {
                    e.way.remember_in(dir.join(KEY).join("first-use.json"));
                    return Arc::new(e);
                }
                #[cfg(any(test, feature = "testing"))]
                let vault: Arc<testing::Drawer> = Arc::default();
                let way = Way::real();
                way.remember_in(dir.join(KEY).join("first-use.json"));
                Arc::new(Engine::new(way, store::Store::over(Arc::new(vault))))
            })
            .clone()
    }
}

/// One call of an op: the session, the engine, and the sign-in it began with.
#[derive(Clone)]
pub(crate) struct Desk {
    ctx: Ctx,
    engine: Arc<Engine>,
    turn: u64,
}

/// An answer of OvrC and when it came.
pub(crate) struct Got {
    at: u64,
    v: Value,
}

impl Desk {
    /// Ask OvrC now. When the sign-in has run out, the program signs in again by itself, once, and asks
    /// once more: also for a change, because OvrC did nothing with it.
    async fn ask(&self, call: Call, tries: Tries) -> Result<Value, Trouble> {
        // Twice only when another window of the program had a newer token that was over too.
        for n in 0..3 {
            match self.engine.way.ask(self.turn, &call, tries).await {
                Err(t) if t.kind == Kind::SignedOut => {
                    // The sign-in is good and this one call says no again: that is its own error, and no
                    // reason to sign anybody out.
                    if self.renew().await? == Renewed::WasGood && n > 0 {
                        return Err(t.only_here());
                    }
                }
                r => return r,
            }
        }
        Err(Trouble::new(Kind::SignedOut))
    }

    /// The same, but an answer that is not older than `ttl` will do. Two who want the same one share it.
    /// An answer belongs to the sign-in it came with.
    async fn got(&self, name: &str, ttl: u64, again: bool, call: Call, tries: Tries) -> AreaResult<Arc<Got>> {
        let key = format!("{KEY}:{}:{name}", self.turn);
        if again {
            self.ctx.invalidate(&key);
        }
        self.ctx.cached(&key, Duration::from_secs(ttl), || async { Ok(Got { at: now(), v: self.ask(call, tries).await? }) }).await
    }

    /// These answers are old now: something was changed.
    fn stale(&self, names: &[&str]) {
        for n in names {
            self.ctx.invalidate(&format!("{KEY}:{}:{n}", self.turn));
        }
    }

    fn forget_answers(&self) {
        self.ctx.invalidate("ovrc:");
        self.engine.yes.lock().unwrap().clear();
        self.engine.questions.lock().unwrap().clear();
        self.engine.looked.lock().unwrap().clear();
        *self.engine.takeover.lock().unwrap() = takeover::Memory::default();
    }

    /// Put a question before the person. Sends nothing: the names stand in `detail`, not in the message, because the
    /// message goes into the log. The same question asked twice stays one.
    fn question(&self, todo: power::Todo, name: &str, says: &str, warnings: Vec<String>, typed: bool, old: bool) -> AreaError {
        self.ask_person(todo, name, says, warnings, typed.then(|| name.to_string()), old)
    }

    /// The same, with the word the person has to type.
    fn ask_person(&self, todo: power::Todo, name: &str, says: &str, warnings: Vec<String>, typed: Option<String>, old: bool) -> AreaError {
        let mut all = self.engine.questions.lock().unwrap();
        let mut q = match all.iter().position(|q| q.todo == todo).map(|i| all.remove(i)) {
            Some(q) if q.says == says && q.warnings == warnings && q.typed == typed && q.until > Instant::now() => q,
            _ => Question { ask: word(), name: name.into(), says: says.into(), warnings, typed, todo, until: Instant::now() },
        };
        q.until = Instant::now() + OPEN;
        let told = q.told();
        all.push(q);
        let m = if old { "Something changed since that question, or it was open too long. Nothing was sent. Read it again." } else { "Nothing was sent. A person has to say yes to this first, in the window of the program: the tab OvrC." };
        AreaError::new(409, "needs_yes", m).with_detail(told)
    }

    /// The questions that wait, for the screen.
    fn open_questions(&self) -> Vec<Value> {
        self.engine.questions.lock().unwrap().iter().filter(|q| q.until > Instant::now()).map(Question::told).collect()
    }

    /// The person's answer. **The only way to a yes**, and `person()` in [`OPS`] keeps every AI out of it.
    async fn answer(&self, a: &Args) -> AreaResult {
        let (ask, yes) = (a.str("ask")?, a.bool("yes")?);
        let q = {
            let mut all = self.engine.questions.lock().unwrap();
            all.retain(|q| q.until + LATE > Instant::now());
            let at = all.iter().position(|q| q.ask == ask).ok_or_else(|| AreaError::new(409, "question_over", "This question is not open any more. Nothing was sent."))?;
            // A wrong name does not use up the question.
            if yes && !self.ctx.is_practice() && all[at].typed.as_ref().is_some_and(|n| !typed_right(a.opt_str("typed").ok().flatten(), n)) {
                let m = if matches!(all[at].todo, power::Todo::Takeover(_)) { "What was typed is not what the question asks for. Nothing was sent." } else { "The name that was typed is not the name of this outlet. Nothing was sent." };
                return Err(AreaError::new(409, "wrong_name", m));
            }
            if self.ctx.is_practice() { all[at].clone() } else { all.remove(at) }
        };
        if !yes {
            return Ok(json!({ "sent": false }));
        }
        let said = if q.until > Instant::now() { q.says } else { String::new() };
        match q.todo {
            power::Todo::Restart(id) => self.restart(id, Some(said)).await.map(live),
            power::Todo::Outlet { device, outlet, to, person } => self.outlet_set(device, outlet, to, person, Some(said)).await.map(live),
            power::Todo::Takeover(t) => Box::pin(self.take_over(t, Some(said))).await,
        }
    }

    /// A word for the yes to a registration, which is for a person only.
    fn new_yes(&self, about: &str, says: &str) -> String {
        let word = word();
        let mut all = self.engine.yes.lock().unwrap();
        all.retain(|_, y| y.until > Instant::now());
        all.insert(word.clone(), Yes { about: about.into(), says: says.into(), until: Instant::now() + YES });
        word
    }

    /// One change at a time for each device.
    fn begin(&self, device: &str) -> AreaResult<Busy> {
        if !self.engine.busy.lock().unwrap().insert(device.into()) {
            return Err(AreaError::conflict("The first one is not finished yet."));
        }
        Ok(Busy(self.engine.clone(), device.into()))
    }
}

/// Something was switched, nothing was set: there is nothing for Undo.
fn live(mut v: Value) -> Value {
    v["live"] = json!(true);
    v
}

fn word() -> String {
    c4_ctx::c4_core::cloud::uuid4_hex()[..8].to_string()
}

/// What came out when the sign-in was looked at again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Renewed {
    /// There is another token now.
    Signed,
    /// The token there was is still good. Only one call did not like it.
    WasGood,
}

struct Busy(Arc<Engine>, String);
impl Drop for Busy {
    fn drop(&mut self) {
        self.0.busy.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
    }
}

/// A read the answer can do without: `None` when OvrC says no to it. Signed out, or no internet, stays an error.
fn soft<T>(r: AreaResult<T>) -> AreaResult<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e) if matches!(e.code.as_str(), "not_signed_in" | "no_answer") => Err(e),
        Err(_) => Ok(None),
    }
}

/// The name a person typed: capitals and spaces at the ends do not matter.
fn typed_right(typed: Option<&str>, name: &str) -> bool {
    typed.is_some_and(|t| t.trim().to_lowercase() == name.trim().to_lowercase())
}

/// Milliseconds since 1970.
pub(crate) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A file only its owner can read, written beside its place first.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent().filter(|d| !d.exists()) {
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let tmp = path.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    if !OPS.iter().any(|o| o.name == op) {
        return Err(AreaError::unknown_op(KEY, op));
    }
    #[cfg(any(test, feature = "testing"))]
    testing::run::takes(op, &args);
    let a = Args::new(args);
    let mut d = Desk { ctx: ctx.clone(), engine: Engine::of(ctx), turn: 0 };
    d.wake().await;
    d.turn = d.engine.way.turn();
    match op {
        "status" => return Ok(d.status()),
        "sign_in" => return Box::pin(d.sign_in(&a)).await,
        "sign_in_code" => return Box::pin(d.sign_in_code(&a)).await,
        "sign_in_paste" => return Box::pin(d.sign_in_paste(&a)).await,
        "sign_out" => return d.sign_out().await,
        // These work while nobody is signed in: they are what a sign-in can wait for.
        "terms" => return Box::pin(d.terms()).await,
        "terms_accept" => return Box::pin(d.terms_accept(&a)).await,
        "password_lost" => return Box::pin(d.password_lost(&a)).await,
        "password_new" => return Box::pin(d.password_new(&a)).await,
        "dealer_code" => return Box::pin(d.dealer_code(&a)).await,
        // The controller's own line: OvrC is not asked.
        "register_code" => return d.register_code(&a),
        "takeover_advice" => return takeover::advice(&a),
        "map_find" => return takeover::map_find(&a),
        "place_find" => return place::place_find(&a),
        // Signed out is an answer there: every page asks it.
        "house" => return Box::pin(d.known_house(&a)).await,
        _ => d.need_account()?,
    }
    match op {
        "customers" => Box::pin(d.customers(&a)).await,
        "locations" => Box::pin(d.locations(&a)).await,
        "devices" => Box::pin(d.devices(&a)).await,
        "device" => Box::pin(d.device(&a)).await,
        "notifications" => Box::pin(d.notifications(&a)).await,
        "this_house" => Box::pin(d.this_house(&a)).await,
        "outlets" => Box::pin(d.outlets(&a)).await,
        "restart" => Box::pin(d.restart(Id::new(a.str("device")?)?, None)).await,
        "outlet_set" => Box::pin(d.ask_outlet(&a, false)).await,
        "outlet_network" => Box::pin(d.ask_outlet(&a, true)).await,
        "answer" => Box::pin(d.answer(&a)).await,
        "controllers" => Box::pin(d.controllers(&a)).await,
        "controller" => Box::pin(d.controller(&a)).await,
        "register_check" => Box::pin(d.register_check(&a)).await,
        "register_state" => Box::pin(d.register_state(&a)).await,
        "accounts" => Box::pin(d.accounts(&a)).await,
        "register_again_check" => Box::pin(d.register_again_check(&a)).await,
        "register_again" => Box::pin(d.register_again(&a)).await,
        "register" => Box::pin(d.register(&a)).await,
        _ => Box::pin(d.takeover_op(op, &a)).await,
    }
}
