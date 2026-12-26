//! What a Composer programmer calls things, in one table: the word, where it stands there, and where it leads here. The
//! command search and Help > Coming from Composer are made from it. A word that leads nowhere has an answer instead.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To { /** A command. */ Run(&'static str), /** A page of the navigation. */ Page(&'static str), /** A part of a page: the page, what it is asked, with which word, and where that stands. */ Tab(&'static str, &'static str, &'static str, &'static str), /** Control4's own page, in the browser: the address from Composer's settings. */ Web(&'static str), /** Not here: what to do instead. */ Say(&'static str) }
use To::*;
/// Composer's word, its menu or window there, and where it leads.
pub const WORDS: &[(&str, &str, To)] = &[
    ("Connect to Director", "File", Run("shell.connect")), ("Disconnect from Director", "File", Run("shell.disconnect")),
    ("Local System", "Connect", Run("shell.connect")), ("Remote System", "Connect", Run("shell.remote")), ("Virtual System", "Connect", Say("No pretend controller here. Plan works without one")),
    ("Load Project", "File", Run("shell.load")), ("Clear Project", "File", Run("tools.clear_project")),
    ("Back Up", "File", Run("shell.backup")), ("Back Up As", "File", Run("shell.backup_as")),
    ("Backup to Cloud", "File", Say("Not in this program. Back Up keeps a copy on this computer")), ("Cloud Management", "File", Say("Not in this program. Back Up keeps a copy on this computer")),
    ("Refresh", "File", Run("app.refresh")), ("Refresh Navigators", "File", Run("shell.refresh_navigators")), ("Validate Project", "File", Run("tools.check")), ("Exit", "File", Run("shell.exit")),
    ("Undo", "Edit", Run("app.undo")), ("Redo", "Edit", Run("app.redo")), ("Undo History", "Edit", Run("app.history")), ("Rename", "Edit", Run("system.rename")), ("Delete", "Edit", Run("system.remove")),
    ("Find and Replace", "Programming", Run("script.replace")), ("Expand All", "View", Run("system.expand")), ("Collapse Rooms", "View", Run("system.rooms")), ("Collapse Devices", "View", Run("system.devices")),
    ("System Design", "View", Page("system")), ("Connections", "View", Page("connections")), ("Media", "View", Page("media")), ("Agents", "View", Page("agents")), ("Programming", "View", Page("script")),
    ("Items", "System Design", Run("system.pane")), ("My Drivers", "System Design", Tab("system", "items", "my_drivers", "System Design > Items > My Drivers")), ("Search", "System Design", Tab("system", "items", "search", "System Design > Items > Search")), ("Discovered", "System Design", Tab("system", "items", "discovered", "System Design > Items > Discovered")), ("Properties", "System Design", Tab("system", "tab", "", "System Design > Properties")), ("Advanced Properties", "System Design", Tab("system", "tab", "advanced", "System Design > a device > Advanced Properties")),
    ("List View", "System Design", Tab("system", "tab", "list", "System Design > List View")), ("Summary", "System Design", Tab("system", "tab", "summary", "System Design > Summary")),
    ("Brightness", "System Design", Tab("system", "tab", "", "System Design > a light > Properties (Brightness)")), ("Rates", "System Design", Tab("system", "tab", "", "System Design > a light > Properties (Rates)")), ("Color", "System Design", Tab("system", "tab", "", "System Design > a light > Properties (Color)")),
    ("Audio Video Devices", "System Design", Tab("system", "tab", "av", "System Design > a room > Audio Video Devices")), ("Conditionals", "Programming", Page("script")), ("Lighting Defaults", "System Design", Tab("system", "tab", "lighting", "System Design > the project > Lighting Defaults")), ("Allowed Networks", "System Design", Tab("system", "tab", "networks", "System Design > the project > Allowed Networks")),
    ("Information", "System Design", Tab("system", "tab", "information", "System Design > the project > Information")),
    ("System Owner", "System Design", Tab("system", "tab", "information", "System Design > the project > Information")),
    ("Dealer Information", "System Design", Tab("system", "tab", "information", "System Design > the project > Information")),
    ("Project Notes", "System Design", Tab("system", "tab", "information", "System Design > the project > Information")),
    ("Zigbee Configuration", "System Design", Run("tools.zigbee")), ("Z-Wave Configuration", "System Design", Tab("connections", "network", "zwave", "Connections > Network > Z-Wave Network")), ("Edit Driver", "System Design", Run("system.edit_driver")), ("Export Driver", "System Design", Run("system.export_driver")),
    ("Bindings", "Connections", Page("connections")), ("Control Audio Video Connections", "Connections", Page("connections")), ("Network", "Connections", Tab("connections", "network", "", "Connections > Network")),
    ("Identify", "Connections", Run("connections.identify")), ("Replace Device", "System Design", Run("system.replace")),
    ("Add Agent", "Agents", Run("agents.add")), ("Script Actions", "Programming", Page("script")), ("Execute", "Programming", Run("script.run")), ("Select Media", "Programming", Page("script")),
    ("Disable Event", "Programming", Run("script.event")), ("Enable Event", "Programming", Run("script.event")), ("Change to Customer", "Programming", Run("script.owner")), ("Change to Dealer", "Programming", Run("script.owner")),
    ("Create New Driver", "Driver", Run("drivers.new")), ("Copy Existing Driver", "Driver", Run("drivers.copy")), ("Edit Existing Driver", "Driver", Run("drivers.workshop")), ("Add or Update Driver or Agent", "Driver", Run("drivers.import")), ("Manage Drivers and Agents", "Driver", Run("drivers.manage")),
    ("Broadcast Stations", "Media", Page("media")), ("Default Volume", "Media", Page("media")), ("Hide Source", "Media", Tab("system", "tab", "navigator", "System Design > a room > Navigator")), ("Media Scanning Options", "Media", Page("media")),
    ("Clear Media List", "Media", Run("media.clear")), ("Export Media List", "Media", Run("media.export_list")), ("Import Media List", "Media", Run("media.import_list")),
    ("System Manager", "Tools", Run("tools.c4.sysman")), ("System Diagnostics", "Tools", Run("tools.system")), ("Update Manager", "Tools", Run("tools.update")), ("Detective Suite", "Tools", Run("tools.detective")), ("Zigbee Health", "Tools", Run("tools.zigbee")),
    ("Reports", "Tools", Run("tools.report")), ("Device Logs", "Tools", Run("tools.logs")), ("Composer Logs", "Tools", Run("shell.log")), ("Director Messages", "Tools", Run("tools.events")), ("Network Tools", "Tools", Page("net")), ("Dealer Account", "Tools", Run("shell.account")),
    ("Account Services", "Tools", Run("tools.account_services")), ("OS Management Packages", "Tools", Say("Not needed here: this program works with every version")), ("Controller Migration Wizard", "Tools", Run("tools.migrate")), ("C4 ToolBox", "Tools", Run("tools.toolbox")),
    ("Documentation Library", "Help", Run("app.docs")), ("Report Issue", "Feedback", Run("field.report")), ("Check for Updates", "Help", Run("field.updates")), ("Online User Guide", "Help", Web("http://ctrl4.co/os30-proug-MftiL")), ("Getting Started", "Help", Web("http://ctrl4.co/os30-progs-hY3GH")), ("What's New - Composer", "Help", Say("Check for Updates says what is new in this program")), ("What's New - OS", "Help", Web("http://ctrl4.co/cpro-whatsnew")), ("Chat with Support", "Help", Web("http://ctrl4.co/composerchat")), ("Tech Community", "Help", Web("https://ctrl4.co/tc")), ("Driver Suggestions", "Feedback", Say("A form to Control4 that only Composer can send")), ("Reset Composer Layout", "Help", Run("shell.reset_layout")), ("About Composer Pro", "Help", Run("shell.about")),
];
/// Composer's words that lead to this command or page, in small letters.
pub fn lead_to(id: &str) -> impl Iterator<Item = &'static str> + '_ { WORDS.iter().filter(move |w| matches!(w.2, Run(x) | Page(x) if x == id)).map(|w| w.0) }

#[cfg(test)]
mod tests {
    use super::*;
    /// Typed in by hand from the menus of Composer Pro.
    const MENUS: &str = "Connect to Director|Disconnect from Director|Load Project|Clear Project|Back Up|Back Up As|Backup to Cloud|Cloud Management|Refresh|Refresh Navigators|Validate Project|Exit|Undo|Redo|Undo History|Rename|Delete|Expand All|Collapse Rooms|Collapse Devices|System Design|Connections|Media|Agents|Programming|Create New Driver|Copy Existing Driver|Edit Existing Driver|Add or Update Driver or Agent|Manage Drivers and Agents|Clear Media List|Export Media List|Import Media List|System Manager|System Diagnostics|Update Manager|Detective Suite|Zigbee Health|Reports|Device Logs|Composer Logs|Network Tools|Dealer Account|Account Services|OS Management Packages|Controller Migration Wizard|C4 ToolBox|Documentation Library|Report Issue|Check for Updates|Reset Composer Layout|About Composer Pro|Online User Guide|What's New - Composer|What's New - OS|Chat with Support|Tech Community|Driver Suggestions";
    #[test]
    fn every_word_of_composers_menus_leads_somewhere() {
        for w in MENUS.split('|') { assert!(WORDS.iter().any(|x| x.0 == w), "{w}") }
        for (i, (w, _, to)) in WORDS.iter().enumerate() {
            assert!(!WORDS[..i].iter().any(|x| x.0 == *w), "{w} stands there twice");
            if let Say(t) = to { assert!(t.len() < 62, "{w}: the answer fits its line") }
        }
        // A part of a page says where it stands, by the name of that page first.
        for w in WORDS { if let Tab(p, _, _, place) = w.2 { assert!(place.starts_with(if p == "system" { "System Design > " } else { "Connections > " }), "{}", w.0) } }
        assert_eq!(lead_to("app.docs").collect::<Vec<_>>(), ["Documentation Library"]);
    }
}
