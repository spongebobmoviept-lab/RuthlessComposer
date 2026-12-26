//! The parts of the page Control: configuration, routines, programs, cloud backups and rooms. The real engine is behind them, with its pretended OvrC.
use crate::Look;
use crate::house::Start;
use crate::house::ovrc::id;
use crate::house::ovrc::real::Real;
use area::{Msg, Value, json};
use c4_area_ovrc::testing::{self as made_up, ROUTINE_PASSWORD};

const IN: Start = Start { scanned: true, project: true, other: false, ovrc: true, believes: false, newjob: false, takeover: false };
fn open(real: &Real, part: &str) -> Look { let mut l = Look::sized(IN, 1500.0, 2400.0, |r| real.behind(r)); l.see("Front Gate"); l.tab("ovrc"); l.see("Rack Switch"); l.page("Control"); l.press(part); l }
fn calls(l: &mut Look, op: &str) -> Vec<Value> { l.t.calls("ovrc", op) }
fn soon(l: &mut Look, text: &str) { l.wait(30, &format!("\"{text}\" does not come"), |l| l.has(text)) }
fn went(l: &mut Look, m: impl Fn(&Msg) -> bool) -> bool { l.t.world().sent.iter().any(m) }

#[test]
fn what_ovrc_knows_and_hdmi_control() {
    let real = Real::new();
    real.stand.change(|w| w.director["cecDriverState"] = json!({ "supported": true, "enabled": false }));
    let mut l = open(&real, "Configuration");
    soon(&mut l, "3.4.3.700000");
    l.press("HDMI control");
    l.press("Change it");
    soon(&mut l, "HDMI control is on.");
    assert_eq!(real.last().1, json!({ "enable": true }));
    // Its two reads that make it work are questions too, and a no sends nothing.
    let n = real.stand.changes().len();
    l.press("Report in now...");
    l.press("Cancel");
    assert_eq!(real.stand.changes().len(), n);
    l.press("Report in now...");
    l.press("Report in");
    l.until("it went out", |_| real.last().0.contains("checkin"));
    // The way back is always there.
    l.press("Controllers");
    l.see("Connected now");
}

#[test]
fn a_routine_from_the_gallery_to_its_settings() {
    let real = Real::new();
    let mut l = open(&real, "Routines");
    l.see("Not filled in yet");
    l.press("Add Vacation...");
    l.press("Add it");
    soon(&mut l, "Open it and fill in its settings.");
    l.press("Settings of Good Night");
    l.see("10:30 PM");
    assert!(l.has("A password. It is not shown") && !l.has(ROUTINE_PASSWORD));
    l.press("Change Lights...");
    l.press("Hall");
    l.press("Kitchen");
    assert!(l.find("Save...")[0].off, "it needs one of them");
    l.press("Porch");
    l.press("Save...");
    l.see("set \"Lights\" to \"Porch\" instead of \"Hall, Kitchen\"");
    l.press("Change it");
    soon(&mut l, "It is set.");
    assert_eq!(real.last().1["value"], "103");
    l.press("Run it now...");
    l.see("Press \"Run it now\"");
    l.press("Back to the form");
    l.press("All routines");
    l.press("Delete Good Night...");
    assert!(l.find("Delete").iter().all(|t| t.off), "its name first");
    l.write("The name", "Good Night");
    l.press("Delete");
    soon(&mut l, "It is gone.");
    assert_eq!(real.last().0, "DELETE v1/control4/routines/{}/4".replace("{}", made_up::EA1));
}

#[test]
fn without_the_agent_there_is_a_way_to_it() {
    let real = Real::new();
    real.stand.change(|w| w.control.routines = None);
    let mut l = open(&real, "Routines");
    l.press("Open Agents");
    assert!(went(&mut l, |m| matches!(m, Msg::Show("agents"))));
}

#[test]
fn a_program_its_log_and_a_question_to_the_controller() {
    let real = Real::new();
    let mut l = open(&real, "Programs and logs");
    l.press("Read the log of Director");
    l.see("line two");
    l.press("Close the log");
    l.not("line two");
    l.press("Start broker...");
    l.press("Do it");
    soon(&mut l, "It runs.");
    // Director is another op, for a person only, and it wants its name.
    l.press("Stop Director...");
    l.see("whole house stands still");
    l.press("Cancel");
    assert_eq!((calls(&mut l, "director_stop").len(), calls(&mut l, "program_set").len()), (1, 1));
    l.take("What to ask", "How full its disks are");
    l.press("Ask it...");
    l.see("Run \"df -h\"");
    if !l.find("The name").is_empty() { l.write("The name", "Main Controller") }
    l.press("Ask it");
    soon(&mut l, "said df -h");
}

#[test]
fn a_cloud_backup_comes_back_only_with_a_way_home() {
    let real = Real::new();
    real.stand.os_four();
    let mut l = open(&real, "Cloud backups");
    l.see("1 cloud backup.");
    l.press("Change when...");
    l.press("Mon");
    l.press("Save...");
    l.press("Change it");
    soon(&mut l, "It is set.");
    let clock = real.last().1["backupSettings"]["backupDays"].clone();
    assert!(clock.to_string().contains("true"), "{clock}");
    let bring = |l: &mut Look| { let name = l.things().into_iter().map(|t| t.name).find(|n| n.starts_with("Bring back the one of")).expect("a backup"); l.press(&name) };
    // Another house, or none: what is missing stands there with its button.
    bring(&mut l);
    soon(&mut l, "Connect...");
    made_up::connected(&real.ctx, Some((made_up::EA1_NAME, "Lake House", 9)));
    bring(&mut l);
    l.press("Make the backup...");
    assert!(went(&mut l, |m| matches!(m, Msg::Other { to: "tools", what: "open", data } if data == "tools.backup")));
    assert!(!real.stand.changes().iter().any(|a| a.path.contains("restore")));
}

#[test]
fn the_rooms_of_the_project_with_one_click() {
    let real = Real::new();
    real.stand.change(|w| w.rooms = json!([{ "id": "room-1", "name": "Rack", "isDefault": true }, { "id": "room-2", "name": "Hall", "order": 1, "isDefault": false }]));
    made_up::connected(&real.ctx, Some((made_up::EA1_NAME, "Lake House", 9)));
    made_up::project_rooms(&real.ctx, &["Hall", "Kitchen", "Porch"]);
    let mut l = open(&real, "Rooms");
    l.see("2 rooms of the project are not in OvrC yet.");
    l.press("Take over Porch...");
    l.press("Make it");
    l.wait(30, "it is taken over", |l| l.find("Take over Porch...").is_empty() && !l.find("Rename Porch...").is_empty());
    assert_eq!(real.last().1["room"]["name"], "Porch");
    assert_eq!(calls(&mut l, "rooms_take"), [json!({ "location": id(0x11), "rooms": ["Porch"] })]);
    l.press("Rename Hall...");
    l.write("Name", "Entry");
    l.press("Save...");
    l.press("Rename it");
    soon(&mut l, "It is \"Entry\" in OvrC now.");
    // OvrC's own first room has no such buttons.
    assert!(l.find("Rename Rack...").is_empty() && l.has("neither be renamed nor deleted"));
}
