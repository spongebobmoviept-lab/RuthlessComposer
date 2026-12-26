//! One change that the engine asks about first: start the op, show its question, bring the person's yes, and hand on what
//! came of it. "New customer..." and the road back both use it. The questions are the engine's own words; what stands here is only
//! the title, the button, and what else the person should know.
use super::saving::{self, Saving};
use super::shapes::{read, same_name};
use area::{AreaError, Cx, Jobs, Value, json};
use egui::{RichText, Ui};
use kit::theme::body_medium;
use kit::{Icon, colors, controls, dialog, states};
use serde::{Deserialize, Deserializer};

/// How a question looks. `more` stands under the engine's sentence.
#[derive(Clone, Default)]
pub struct How { pub title: &'static str, pub yes: &'static str, pub danger: bool, /** What has to be typed: "name", "address" or "word". */ pub typing: &'static str, pub more: Vec<String>, /** Large, above everything: what has to be right, like the address a mail goes to. */ pub big: String, /** What the way back is called, when it is more than "Cancel". */ pub no: &'static str, /** "Back up first" stands beside it. */ pub backup: bool }

/// What became of it.
pub enum Came<T> { Done(T, Went), /** The person said no. Nothing was sent. */ No(T), Failed(T, AreaError), SignedOut(AreaError) }

/// The answer of a change that went out, as every one of them has it.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Went {
    pub sent: bool,
    /// A read afterwards proved it, or did not show it. Nothing: nobody knows.
    pub done: Option<bool>,
    pub says: String,
    pub note: String,
    pub ovrc_says: String,
    #[serde(deserialize_with = "named")]
    pub customer: Named,
    #[serde(deserialize_with = "named")]
    pub location: Named,
    pub sent_at: i64,
    /// The address of a page that was opened for him.
    pub link: String,
    /// What a controller said to a command.
    pub output: String,
    /// A code that is shown once.
    pub code: String,
}
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Named { pub id: String, pub name: String }
/// Many changes say only the number of the house: that is no strange answer.
fn named<'de, D: Deserializer<'de>>(d: D) -> Result<Named, D::Error> { Ok(match Value::deserialize(d)? { Value::String(id) => Named { id, ..Default::default() }, v => serde_json::from_value(v).unwrap_or_default() }) }

/// What stands on the page after a change, until the next one: good, or not, and why.
#[derive(Clone)]
pub struct Said { pub good: bool, pub text: String, pub code: String }
impl Said {
    pub fn went(w: &Went) -> Said {
        let mut text = if w.says.is_empty() { if w.done == Some(true) { "Done." } else { "It was sent. Whether it took is not known yet. Look again in a minute, before you repeat it." }.to_string() } else { w.says.clone() };
        for t in [&w.note, &w.ovrc_says] { if !t.is_empty() && !text.contains(t.as_str()) { text += &format!(" {t}") } }
        Said { good: w.done == Some(true), text, code: String::new() }
    }
    pub fn failed(e: &AreaError) -> Said {
        let own = e.detail.as_ref().and_then(|d| d["ovrc_says"].as_str()).filter(|t| !e.message.contains(t)).map_or(String::new(), |t| format!(" OvrC says: \"{t}\""));
        let text = match e.code.as_str() {
            // The answer got lost and not the call: it may have happened.
            "timeout" | "no_clear_answer" => "OvrC gave no clear answer. It may have happened all the same. Look again in a minute, before you repeat it.".into(),
            "unknown_op" | "area_missing" => "This build of the program cannot do this yet. Nothing was sent. It comes with an update of the program.".into(),
            _ => format!("{}{own}", e.message.trim()),
        };
        Said { good: false, text, code: e.code.clone() }
    }
    pub fn ui(&self, ui: &mut Ui) { states::note(ui, if self.good { Icon::Ok } else { Icon::Warning }, &self.text) }
}

enum Step { Ask, /** With what was typed. */ Do, No }
struct Open { ask: String, says: String, warnings: Vec<String>, name: String, typed: String, /** What went wrong with the last yes. */ again: Option<String> }

pub struct Asking<T> { jobs: Jobs<Step>, about: Option<(T, How, &'static str, Value)>, open: Option<Open>, saving: Saving, /** The questions that were answered here: they are not somebody else's. */ pub over: Vec<String> }
impl<T> Default for Asking<T> { fn default() -> Self { Asking { jobs: Jobs::default(), about: None, open: None, saving: Saving::default(), over: vec![] } } }

impl<T> Asking<T> {
    /// It is on its way: nothing else is asked meanwhile.
    pub fn busy(&self) -> bool { self.about.is_some() }
    /// The question stands on the screen, alone.
    pub fn open(&self) -> bool { self.open.is_some() }
    /// The yes was given, and it is being done now.
    pub fn doing(&self) -> bool { self.jobs.running(|s| matches!(s, Step::Do)) }
    /// First the question. Nothing is sent by this.
    pub fn want(&mut self, cx: &Cx, about: T, how: How, op: &'static str, args: Value) {
        if self.busy() { return }
        self.jobs.start(Step::Ask, cx.run("ovrc", op, args.clone()));
        self.about = Some((about, how, op, args));
    }
    /// A question that somebody else asked: show it here.
    pub fn show(&mut self, about: T, how: How, question: &Value) {
        if self.busy() { return }
        self.about = Some((about, how, "", Value::Null));
        self.put(question, None);
    }
    /// Somebody has to sign in: what waited for an answer is over, and nothing goes out later by itself.
    pub fn forget(&mut self) {
        if self.doing() { return }
        if let Some(o) = self.open.take() { self.over.push(o.ask) }
        (self.about, self.jobs) = Default::default();
    }
    fn put(&mut self, d: &Value, again: Option<String>) {
        let t = |k: &str| d[k].as_str().unwrap_or("").to_string();
        self.open = Some(Open { ask: t("ask"), says: t("says"), warnings: d["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect(), name: t("type"), typed: String::new(), again });
    }

    /// Call it in every frame. Draws the question while there is one.
    pub fn ui(&mut self, cx: &mut Cx) -> Option<Came<T>> {
        for (step, r) in self.jobs.done() {
            match (step, r) {
                (Step::No, _) => {}
                (_, Err(e)) if e.code == "not_signed_in" || e.status == 401 => { (self.about, self.open) = (None, None); return Some(Came::SignedOut(e)) }
                (step, Err(e)) if e.code == "needs_yes" && e.detail.as_ref().is_some_and(|d| d["ask"].is_string()) => {
                    let again = matches!(step, Step::Do).then(|| "Something changed since you read this, so nothing was sent. Read it once more.".to_string());
                    self.put(&e.detail.unwrap_or_default(), again);
                }
                // It was open too long. The same once more, when it was asked here.
                (Step::Do, Err(e)) if e.code == "question_over" && self.about.as_ref().is_some_and(|a| !a.2.is_empty()) => {
                    let (_, _, op, args) = self.about.as_ref()?;
                    self.jobs.start(Step::Ask, cx.run("ovrc", op, args.clone()));
                }
                (_, Err(e)) => { let (about, ..) = self.about.take()?; return Some(Came::Failed(about, e)) }
                (_, Ok(v)) => { let (about, ..) = self.about.take()?; return Some(match read::<Went>(v) { Ok(w) => Came::Done(about, w), Err(e) => Came::Failed(about, e) }) }
            }
        }
        if self.about.is_some() { cx.ctx.request_repaint_after(std::time::Duration::from_millis(200)) }
        if self.open.is_some() { self.saving.work(cx) }
        let (o, (_, how, ..)) = (self.open.as_mut()?, self.about.as_ref()?);
        let (mut yes, mut no, mut backup, mut look) = (false, false, false, false);
        let saves = self.saving.runs();
        let ready = !saves && (o.name.is_empty() || same_name(&o.typed, &o.name));
        let stay = dialog::show(cx.ctx, how.title, 480.0, |ui| {
            if let Some(t) = &o.again { states::note(ui, Icon::Warning, t); ui.add_space(4.0) }
            if !how.big.is_empty() { big(ui, &how.big) }
            ui.add(egui::Label::new(&o.says).wrap());
            for t in &how.more { ui.add_space(4.0); ui.add(egui::Label::new(t).wrap()); }
            for w in &o.warnings { ui.add_space(2.0); states::note(ui, Icon::Warning, w) }
            if how.backup { look = self.saving.line(ui) }
            if o.name.is_empty() { return }
            ui.add_space(6.0);
            let what = if how.typing.is_empty() { "name" } else { how.typing };
            ui.horizontal_wrapped(|ui| { ui.label(format!("Type the {what} to go on:")); ui.label(RichText::new(&o.name).font(body_medium()).color(colors().strong)); });
            controls::named(controls::start_here(controls::field(ui, &mut o.typed, "", 0.0)), &format!("The {what}"));
        }, |ui| {
            yes = controls::button_with(ui, Icon::None, how.yes, if how.danger { controls::Tone::Danger } else { controls::Tone::Primary }, ready, if saves { "The backup is being made..." } else { "Type it as it stands there first" }).clicked();
            no = controls::button(ui, Icon::None, if how.no.is_empty() { "Cancel" } else { how.no }).clicked();
            if how.backup { ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| backup = self.saving.button(ui, "Back up first")); }
        });
        if backup { self.saving.start(cx) }
        if yes {
            let o = self.open.take()?;
            let mut a = json!({ "ask": o.ask, "yes": true });
            if !o.name.is_empty() { a["typed"] = json!(o.typed.trim()) }
            self.over.push(o.ask);
            self.jobs.start(Step::Do, cx.run("ovrc", "answer", a));
        } else if no || look || !stay {
            // Closed without a yes: that is a no, and nobody finds it open later.
            let o = self.open.take()?;
            self.jobs.start(Step::No, cx.run("ovrc", "answer", json!({ "ask": o.ask, "yes": false })));
            self.over.push(o.ask);
            if look { saving::page(cx) }
            return self.about.take().map(|a| Came::No(a.0));
        }
        None
    }
}

/// One thing that has to be right, as large as a title.
pub fn big(ui: &mut Ui, text: &str) { ui.add(egui::Label::new(RichText::new(text).font(egui::FontId::new(kit::sizes().font + 6.0, kit::theme::semibold())).color(colors().strong)).wrap()); ui.add_space(4.0); }

/// The changes that are asked about here.
const OPS: &[&str] = &["customer_new", "location_new", "location_change", "hub_claim", "director_on", "register_new", "handoff_send", "handoff_cancel", "unregister", "account_move", "device_move"];
/// An AI may have asked one of them: then it can be answered here.
pub fn knows(q: &Value) -> bool { q["op"].as_str().is_some_and(|op| OPS.contains(&op)) }
/// What is missing is filled in there, and nothing is lost.
const BACK: &str = "Back to the form";
/// The title and the button of each question. One place, so that a question looks the same whoever asked it.
pub fn how(op: &str) -> How {
    let h = |title, yes, danger, typing| How { title, yes, danger, typing, ..Default::default() };
    match op {
        "customer_new" => How { no: BACK, ..h("Make this customer?", "Make the customer", false, "") },
        "location_new" => How { no: BACK, ..h("Make this location?", "Make the location", false, "") },
        "location_change" => How { no: BACK, ..h("Change this location?", "Change it", false, "") },
        "customer_change" => How { no: BACK, ..h("Change this customer?", "Change it", false, "") },
        "location_delete" => h("Delete this location?", "Delete", true, "name"),
        "customer_delete" => h("Delete this customer?", "Delete", true, "name"),
        "hub_claim" => h("Add it to the location?", "Add it", false, ""),
        "director_on" => h("Switch the Director on?", "Switch it on", false, "name"),
        "register_new" => How { more: vec!["It is sent once. Was it a mistake? \"Unregister...\" on the card of the controller ends it.".into()], ..h("New Control4 account?", "Create it and register", true, "name") },
        "handoff_send" => How { more: vec!["You stay his dealer. If he does nothing with the mail, you keep the account, and you can withdraw the invitation.".into()], ..h("Send the invitation?", "Send the mail", true, "address") },
        "handoff_cancel" => h("Withdraw the invitation?", "Withdraw it", true, "name"),
        "unregister" => How { more: vec!["What else comes in over the internet ends too, like voice assistants. In the house the remotes, keypads and touch screens go on working.".into()], ..h("Unregister this controller?", "Unregister", true, "name") },
        "account_move" => How { more: vec!["These are two steps, one right after the other. If the second does not work, the controller stays unregistered until you register it.".into()], ..h("Move to another account?", "Move it", true, "name") },
        "device_move" => h("Move this device?", "Move it", true, "name"),
        "device_change" => How { no: BACK, ..h("Change this device?", "Change it", false, "") },
        "device_room" => How { no: BACK, ..h("Change the room?", "Change it", false, "") },
        "device_bell" | "house_bell" => h("Change the notifications?", "Change it", false, ""),
        "device_web" => h("Open its web page?", "Open it", false, ""),
        "outlet_change" => How { no: BACK, ..h("Change this outlet?", "Change it", false, "") },
        "outlets_back" => h("Put the outlets back?", "Put them back", true, ""),
        "names_write" => h("Write these names?", "Write them", false, ""),
        "ports_back" => h("Put the old names back?", "Put them back", true, ""),
        "names_network" => h("The house needs one of these ports", "Write them", true, "name"),
        "location_scan" => h("Look over the network once?", "Look", false, "word"),
        "port_change" => How { no: BACK, ..h("Rename this port?", "Rename it", false, "") },
        "port_restart" => h("Restart this port?", "Restart it", true, ""),
        "port_network" => h("The house needs this port to stay online", "Do it", true, "name"),
        "unit_restart" => h("Restart this unit?", "Restart it", true, "name"),
        "line_test" => h("Test the line?", "Start the test", false, ""),
        "device_forget" => h("Take it out of the list?", "Take it out", true, ""),
        "hub_log" => h("Get the log of the hub?", "Mail it to me", false, ""),
        "map_look" => h("Look again what is plugged in where?", "Look again", false, ""),
        "port_power" => h("Switch the power of this port?", "Switch it", true, ""),
        "update_start" => h("Update this device?", "Update it", true, "name"),
        "update_stop" => h("Stop this update?", "Stop it", true, "name"),
        "os_update" => h("Update this controller?", "Update it", true, "name"),
        "os_stop" => h("Stop the update of the controller?", "Stop it", true, "name"),
        "reserve" => How { no: BACK, ..h("Always the same address?", "Yes, do it", false, "") },
        "reservations_back" => h("Put the fixed addresses back?", "Put them back", true, ""),
        "network_back" => h("Put it back as it was?", "Put it back", true, "name"),
        "range_change" | "vlan_change" | "firewall_change" | "forward_change" | "auto_restart" => How { no: BACK, ..h("Change the router?", "Change it", true, "name") },
        "internet_change" => How { no: BACK, ..h("Change the line to the internet?", "Change it", true, "name") },
        "address_change" => How { no: BACK, ..h("Change the address of the device?", "Change it", true, "name") },
        "hub_watch" => How { no: BACK, ..h("Change what the hub looks at?", "Change it", false, "") },
        "auto_claim" => h("Change how new devices come in?", "Change it", false, ""),
        "filter_change" => How { no: BACK, ..h("Change the content filter?", "Change it", false, "") },
        "hub_clock" => How { no: BACK, ..h("Change how often?", "Change it", false, "name") },
        "outlet_set" => h("Switch this outlet?", "Do it", true, "name"),
        "outlet_network" => h("The house needs this outlet to stay online", "Do it", true, "name"),
        "outlets_restart" => h("Restart these outlets?", "Restart them", true, ""),
        "self_restart" => h("Restarts by itself", "Yes, do it", true, "name"),
        "self_restart_host" => How { no: BACK, ..h("Change what it looks at?", "Change it", true, "name") },
        "self_restart_rule" | "self_restart_times" => How { no: BACK, ..h("Change when it restarts by itself?", "Change it", true, "name") },
        "timer_set" => How { no: BACK, ..h("Change what it does by the clock?", "Change it", true, "name") },
        "battery_change" | "battery_alarm" => How { no: BACK, ..h("Change what it does on battery?", "Change it", false, "name") },
        "voltage_range" | "local_control" => h("Change this WattBox?", "Change it", true, "name"),
        "sensor_change" | "button_name" => How { no: BACK, ..h("Change it?", "Change it", false, "") },
        "alarm_change" => How { no: BACK, ..h("Change the alarm?", "Change it", true, "name") },
        "button_empty" => h("Let the button do nothing?", "Yes, do it", true, "name"),
        "button_press" => h("Press this button now?", "Press it", true, "name"),
        "power_back" => h("Put it back as it was?", "Put it back", true, "name"),
        "wifi_radio" => How { no: BACK, ..h("Change the channel?", "Change it", false, "") },
        "wifi_radio_back" => h("Put the channel back?", "Put it back", false, ""),
        "wifi_net_change" => How { no: BACK, ..h("Change this network?", "Change it", true, "name") },
        "wifi_net_new" => How { no: BACK, ..h("Make this network?", "Make it", false, "name") },
        "wifi_net_delete" => h("Delete this network?", "Delete", true, "name"),
        "wifi_net_back" => h("Put the network back as it was?", "Put it back", true, "name"),
        "wifi_apply" => h("Send it to the house now?", "Apply", true, "name"),
        "wifi_best" => h("Look for the best channels?", "Look for them", false, "name"),
        "wifi_share" => h("Show it in the Control4 app?", "Show it", false, "name"),
        "wifi_group_pause" => h("The Wi-Fi of this group", "Yes, do it", false, "name"),
        "routine_add" => h("Add this routine?", "Add it", false, "name"),
        "routine_change" | "routine_set" => How { no: BACK, ..h("Change this routine?", "Change it", false, "name") },
        "routine_delete" => h("Delete this routine?", "Delete", true, "name"),
        "cec_set" => h("Change HDMI control?", "Change it", false, "name"),
        "program_set" => h("Start or stop this program?", "Do it", true, "name"),
        "director_stop" => h("Stop Director?", "Stop it", true, "name"),
        "program_log_level" => h("Change how much it writes down?", "Change it", false, "name"),
        "controller_check_in" => h("Let it report to OvrC now?", "Report in", false, "name"),
        "controller_sync" => h("Let OvrC read the project again?", "Read it", false, "name"),
        "controller_logs" => h("Collect all logs?", "Collect them", false, "name"),
        "controller_command" => h("Ask the controller?", "Ask it", false, "name"),
        "cloud_backup_now" => How { no: BACK, ..h("Back up to the cloud now?", "Back up", false, "name") },
        "cloud_backup_clock" => How { no: BACK, ..h("Change when it backs up?", "Change it", false, "name") },
        "cloud_backup_restore" => How { backup: true, ..h("Bring this backup back?", "Bring it back", true, "name") },
        "room_add" | "rooms_take" => h("Make it in OvrC?", "Make it", false, "name"),
        "room_rename" => How { no: BACK, ..h("Rename this room?", "Rename it", false, "name") },
        "room_delete" => h("Delete this room?", "Delete", true, "name"),
        "camera_set" => How { no: BACK, ..h("Change these settings?", "Change them", false, "name") },
        "camera_messages" => How { no: BACK, ..h("Change the messages to the owner?", "Change them", true, "name") },
        "camera_back" => h("Put it back as it was?", "Put it back", false, "name"),
        "camera_picture_reset" => h("The picture as from the factory?", "Yes, do it", true, "name"),
        "camera_siren" => h("The siren of the camera", "Yes, do it", true, "name"),
        "camera_name" => How { no: BACK, ..h("Rename this camera?", "Rename it", false, "name") },
        "camera_move" => h("Move the camera?", "Move it", false, "name"),
        "camera_do" => How { no: BACK, ..h("Do this with the camera?", "Yes, do it", false, "name") },
        "camera_delete" => h("Delete it from the camera?", "Delete", true, "name"),
        "recorder_erase" => h("Erase every recording on it?", "Erase it", true, "name"),
        "recorder_raid" => h("Switch the RAID?", "Yes, do it", true, "name"),
        "recorder_raid_new" => How { no: BACK, ..h("Make this RAID? What is on the disks is lost", "Make it", true, "name") },
        "recorder_raid_delete" => h("Delete this RAID with its recordings?", "Delete", true, "name"),
        "bridge_area" => h("Change this area?", "Change it", false, "name"),
        "recorder_users" => h("Set the users of it?", "Yes, do it", true, "name"),
        "cameras_hand_over" => h("Hand the cameras over to the owner?", "Hand them over", true, "name"),
        "cameras_ask_access" => h("Ask the owner for access?", "Send the mail", true, "name"),
        "av_set" => h("Change this setting?", "Change it", false, "name"),
        "av_set_own" => h("Change this setting?", "Change it", true, "name"),
        "av_back" => h("Put it back as it was?", "Put it back", false, "name"),
        "av_do" => h("Do this now?", "Yes, do it", false, "name"),
        "av_delete" => h("Delete it?", "Delete", true, "name"),
        "av_wall_new" => How { no: BACK, ..h("Make this video wall?", "Make it", false, "name") },
        "av_profile_new" => How { no: BACK, ..h("Make this sound profile?", "Make it", false, "name") },
        "av_message_new" => How { no: BACK, ..h("Make this announcement?", "Make it", false, "name") },
        "av_sound_new" => h("Put this sound file on the mixer?", "Put it there", false, "name"),
        "av_sign_in_set" => How { no: BACK, ..h("Change the sign-in of the mixer?", "Change it", true, "name") },
        "av_key_set" => How { no: BACK, ..h("Change the network key?", "Change it", true, "name") },
        "lynk_set" => How { no: BACK, ..h("Change the speaker?", "Change it", false, "name") },
        "lutron_remote" => h("Open it for the Lutron app?", "Give me the code", true, "name"),
        "client_invite" => How { no: BACK, ..h("Send the invitation?", "Send the mail", true, "address") },
        "client_invite_again" => h("Send the invitation again?", "Send the mail", true, "address"),
        "client_reach" => How { no: BACK, ..h("Change what he sees?", "Change it", false, "name") },
        "client_change" => How { no: BACK, ..h("Change his app?", "Change it", false, "name") },
        "client_delete" => h("Take his app away?", "Take it away", true, "name"),
        "client_buttons" => h("The buttons in his app", "Yes, do it", false, "name"),
        "button_new" => How { no: BACK, ..h("Give the customer this button?", "Make it", false, "name") },
        "button_change" => How { no: BACK, ..h("Change this button?", "Change it", false, "name") },
        "button_place" => h("Move this button?", "Move it", false, "name"),
        "button_delete" => h("Delete this button?", "Delete", true, "name"),
        "button_run" => h("Press this button now?", "Press it", true, "name"),
        "plan_new" | "plan_four" => How { no: BACK, ..h("Another plan for this house?", "Send it", true, "name") },
        "plan_mail_again" => h("Send him the mail about the plan again?", "Send the mail", true, "name"),
        "customer_data" => h("Ask OvrC for all his data?", "Ask for it", true, "name"),
        "house_link_set" => How { no: BACK, ..h("Keep this link?", "Keep it", false, "name") },
        "house_link_delete" => h("Delete this link?", "Delete", true, "name"),
        "bulb_flash" => h("Let the lights blink?", "Blink", false, "name"),
        "group_new" => How { no: BACK, ..h("Make this group?", "Make it", true, "name") },
        "group_change" => How { no: BACK, ..h("Change this group?", "Change it", true, "name") },
        "group_delete" => h("Delete this group?", "Delete", true, "name"),
        "colleague_change" => How { no: BACK, ..h("Change the name?", "Change it", false, "name") },
        "colleague_mail_again" => h("Send him the mail again?", "Send the mail", true, "address"),
        "colleague_delete" => h("Take him out of your company?", "Take him out", true, "name"),
        "company_owner" => How { no: BACK, ..h("Give your company away?", "Give it to him", true, "name") },
        "dealer_link" => How { no: BACK, ..h("Link this dealer sign-in?", "Link it", true, "word") },
        "dealer_unlink" => h("Take this dealer sign-in out?", "Take it out", true, "word"),
        "my_settings_set" => h("Change what OvrC tells you?", "Change it", false, ""),
        "banner_seen" => h("Put this message away?", "Put it away", false, ""),
        "password_change" => How { no: BACK, ..h("Change your password?", "Change it", true, "address") },
        "code_sure" => h("Confirm your second step?", "Confirm it", false, ""),
        "company_change" => How { no: BACK, ..h("Change your company?", "Change it", false, "name") },
        "company_logo" => h("Take this logo?", "Take it", false, "name"),
        "company_logo_delete" => h("Take the logo away?", "Take it away", true, "name"),
        "notices_seen" => h("Mark all as seen?", "Mark them", false, ""),
        _ => h("Do this in OvrC?", "Yes, do it", true, "word"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_what_was_read_back_is_done() {
        let say = |v: Value| Said::went(&read(v).unwrap());
        assert!(say(json!({ "sent": true, "done": true, "says": "Done. It is there." })).good);
        assert!(!say(json!({ "sent": true, "done": false, "says": "Not there yet." })).good);
        let s = say(json!({ "sent": true, "done": null }));
        assert!(!s.good && s.text.contains("not known"));
        assert!(say(json!({ "sent": true, "done": true, "says": "Done.", "location": "aa01" })).good);
        assert_eq!(read::<Went>(json!({ "location": { "id": "aa01", "name": "Home" } })).unwrap().location.name, "Home");
        assert!(say(json!({ "sent": true, "done": true, "says": "Done.", "note": "The answer was new." })).text.ends_with("The answer was new."));
    }
    #[test]
    fn a_no_in_the_words_of_ovrc() {
        let s = Said::failed(&AreaError::new(409, "refused", "OvrC said no to this.").with_detail(json!({ "ovrc_says": "Bad address" })));
        assert_eq!(s.text, "OvrC said no to this. OvrC says: \"Bad address\"");
        assert!(Said::failed(&AreaError::new(504, "timeout", "x")).text.contains("may have happened"));
        assert!(Said::failed(&AreaError::new(404, "unknown_op", "x")).text.contains("Nothing was sent"));
    }
}
