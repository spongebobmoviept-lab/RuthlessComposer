//! What each page is for, in the program itself: what it does, when one needs it, an example, and what one gets.
//! His list, rows 47 and 55: "Every page explains itself."
use crate::{Page, entry};
use kit::About;

/// What it does, when one needs it, an example, what one gets.
type Words = (&'static str, &'static str, &'static str, &'static str);
fn words(p: Page) -> Words {
    match p {
        Page::Controller => ("Which controller this is, which version it runs, and what state it is in.", "You need the version, the serial facts or the address, or you want to reboot it.", "Support asks: which version does this house run? It stands under Versions.", "A list of facts, and Save To File makes a report of it. For \"is it healthy?\" open System Health."),
        Page::Memory => ("How much memory each driver and each program uses.", "The controller gets slower over days, and you want to know which driver is to blame.", "Leave the page open for an hour. A driver whose Change keeps climbing never gives its memory back: update or remove it.", "One line on top says whether anything grows. The numbers below only matter when it does."),
        Page::Network => ("Which devices the drivers talk to over the network, and what the controller has found there.", "A driver shows offline although the device is on, or you look for a device that was just plugged in.", "Discovered on the Network: a new amplifier shows up with its address, and one click adds it to the project.", "The connection of each driver, the programs that are connected, the ports, and what was found. Addresses are changed in Connections > Network."),
        Page::Setup => ("The clock of the controller, its network address, and a snapshot of all its logs.", "Schedules run at the wrong hour, or the controller needs a fixed address.", "The house is in another time zone than you: The Right Time There sets the clock without counting hours.", "The time it has, the zone of the project beside it, and boxes to change both. Nothing changes before you press a button."),
        Page::Services => ("The programs that run on the controller: what each one does, and Start, Stop and Restart.", "One thing hangs (the menus on the TV, the intercom) and a full reboot would be too much.", "The on-screen menus are frozen: select navigator and press Restart.", "The list with running and stopped, and in words what stands still without each one."),
        Page::Logging => ("The logs the programs on the controller write themselves.", "Support wants a log, or you look for the reason why something stopped at night.", "Pick director, press Read, and press the button in the house that does nothing.", "The lines as they come. What the devices and drivers report is in Device Logs."),
        Page::Update => ("Which version the controller and each device runs, what Control4 offers, and the way to the next version.", "A feature or a driver needs a newer version, or one device stayed behind.", "This house runs 3.4.2: Look for Updates shows 3.4.3, says what has to be done first, and starts it.", "The version of every device, what is newer, and why an update did not go. The project stays as it is."),
        Page::Account => ("The controller and the customer's Control4 account: register with a code, check in, unregister.", "A new controller, a new owner, or the app does not work away from home.", "The customer reads you the 10 digits from their account page: type them here and press Register.", "Whether it is registered, whether it reaches Control4, and before you unregister it: which customer and account it belongs to."),
        Page::Migrate => ("Moves the project, the connections and the Zigbee network from an old controller to a new one.", "A controller is replaced by a newer or a bigger one.", "An EA-1 becomes a CORE 3: choose both, and the page leads through every step in order.", "A plan you see before anything changes, and each step ticked off when it is done."),
        Page::Zigbee => ("How well each Zigbee device hears the controller: keypads, dimmers, remotes, locks.", "A keypad answers late or not at all, or a remote loses its connection in one room.", "Press Read Signal and Routes: a keypad at -85 dBm needs a Zigbee device between it and the controller.", "For each device its signal, its battery and when it was heard last. The weak ones are marked."),
        Page::ToolBox => ("Every job of Control4's C4 ToolBox by its own name.", "You know a job by its name in the C4 ToolBox and look for it here.", "Restart Zigbee Devices after a power cut.", "The job runs on the controller itself, and what it prints comes up here. What stops or erases something asks first."),
        Page::Health => ("Is this controller fine? One plain answer, and the reasons under it.", "Before you leave a house, or when a customer says that everything is slow.", "\"Memory: almost full\" with the way to the driver that uses it.", "Processor, memory, network, services and logs, each with a sentence and, where something is wrong, what to do."),
        Page::Maintenance => ("Restarts one part of the system, or all of it.", "Something hangs. Begin with the smallest part that fits.", "Keypads do not answer after a power cut: restart the Zigbee devices, not the house.", "One button for each part, with what stands still meanwhile. Every one asks first."),
        Page::Patches => ("Small repairs from Control4 between two versions.", "Control4 tells dealers about a patch, for example a new certificate, or support asks for one.", "Select the patch, read about it, and press Install.", "What is installed on this controller and what can be. It is not an update: the version stays."),
        Page::History => ("What the History agent recorded, as a table for a spreadsheet.", "The customer wants to know who opened the door last week.", "Last 7 days, any severity, Export History.", "A .csv file in your downloads folder. Only reads. To only look, use Agents > History."),
        Page::Reach => ("Whether this computer reaches Control4, OvrC and the internet, the same way this program connects.", "Sign-in, updates or remote systems do not work, and you want to know whose fault it is.", "Everything is green but Drivers: a firewall in this office blocks that one address.", "Each address with a tick or the reason."),
        Page::Ports => ("Which ports of this computer are taken, and by which program.", "This program cannot find controllers, because another program holds the port it listens on.", "Composer Pro is still open and has port 1900: close it.", "The ports the C4 ToolBox checks, each free or with the name of the program. It is about this computer only. The ports of another device are in Network."),
        Page::Support => ("One file with everything somebody needs to help you with this program or this system.", "Something went wrong in this program, or Control4's support asks for the logs.", "Write what you did and what came instead, press Make Support Zip, and mail the file.", "A zip in your downloads folder. Nothing is sent by itself: you decide who gets it."),
        Page::Events => ("Everything the controller reports, as it happens.", "You want to see whether a button press or a sensor arrives at all.", "Press a button in the house and watch which line comes up.", "Live lines with time, device and value. Click a device to see only that one."),
        Page::Lua => ("What the drivers print, all in one place, and a line to run Lua in one of them.", "A driver does something odd, and its maker asks for its output.", "Click a device at the left to see only its lines, type a Lua command and press Enter.", "The Lua output of every driver in one place. In Composer this is Tools > Device Logs, and the Lua tab on each driver."),
        Page::Variables => ("Values now, and what they were before.", "A script depends on a variable and you want to see it change.", "Choose Made by Me, pin the variable, and press the button that should change it.", "Every variable of the project. System variables belong to a device and cannot be removed, only watched."),
        Page::Connections => ("Every connection of the project in one list: which device in which room, connected to what, and what is still open.", "A TV shows no picture, and you want to follow the cable on the screen.", "Type the name of the TV: its input and the output it hangs on stand in one row.", "Connected and open inputs and outputs, and one click to the place where they are changed."),
        Page::Programming => ("Every script of the project in one list, with what starts it and what it does.", "A light goes on by itself and you want to know which script does it.", "Type the name of the light: every script that touches it stays in the list.", "The scripts as sentences. A double click opens one in Programming."),
        Page::Check => ("Looks for mistakes in devices, addresses, connections and scripts.", "Before you hand a house over, or after you removed devices.", "\"No address: Kitchen TV\" with the address the last scan found, and a button to use it.", "A list with what is wrong, where, and how to mend it. Looking changes nothing."),
        Page::Report => ("Lists for the customer, the electrician or your own files.", "You need a load schedule, a list of modules, or the text of the keypads.", "Load Schedule: every light with its room and its dimmer, ready to print.", "A table you can save or copy."),
        Page::Backup => ("The backups that lie on this computer, each a whole copy of a project.", "Before any bigger change, and before every update.", "Back Up Now, change the lighting, and Restore if the customer liked it better before.", "The project, its drivers, sounds and wallpaper in a folder here. Making a backup changes nothing on the controller."),
        Page::Compare => ("What is different between the controller now and a backup.", "Something worked last month and does not today.", "Choose last month's backup: a line shows that somebody changed the timer from 3 minutes to 1.", "Every difference in words. It needs one backup to compare with. Only reads."),
        Page::Console => ("Every call the controller knows, sent by hand.", "Only for experts, when support or a driver developer asks for one.", "GetVersionInfo without anything else answers the versions.", "The raw answer. Some calls change the controller at once, without a way back."),
    }
}
pub fn about(p: Page) -> About {
    let (what, when, example, get) = words(p);
    let e = entry(p);
    About { icon: e.icon, title: e.name, what, when, example, get }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_page_says_what_it_is_for() {
        for e in crate::entries() {
            let a = about(e.page);
            for (part, t) in [("what", a.what), ("when", a.when), ("example", a.example), ("get", a.get)] { assert!(t.len() > 20 && t.ends_with(['.', '?']), "{}: {part}: {t}", e.name) }
            assert!(a.what.len() < 170, "{}: one line", e.name);
        }
    }
}
