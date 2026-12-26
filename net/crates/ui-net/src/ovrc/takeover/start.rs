//! The questions, one on each page, and the road that comes of them with everything a person has to know before he begins.
use super::*;

impl Case {
    /// Only a customer with a Control4 login of his own, who stays the owner, can choose his dealer himself.
    pub fn asks_can(&self) -> bool { self.mine == Some(false) && self.new_owner == Some(false) && self.control4 == Some(true) }
    pub fn whole(&self) -> bool { self.mine.is_some() && self.new_owner.is_some() && self.control4.is_some() && (!self.asks_can() || self.can.is_some()) && (self.mine == Some(false) || !self.place.is_empty()) }
    pub fn args(&self) -> Value { json!({ "mine": self.mine == Some(true), "new_owner": self.new_owner == Some(true), "control4": self.control4 == Some(true), "customer_can": self.can == Some(true) }) }
}

/// Where and in what time zone a new location is. The countries and their time zones are those of the form for a new job.
#[derive(Clone)]
pub struct NewPlace { pub name: String, pub zone: String, pub country: String, /** Country and time zone can be seen. */ pub more: bool }
impl Default for NewPlace { fn default() -> Self { let zone = zone_here(); NewPlace { name: String::new(), country: newjob_form::country_of(&zone).unwrap_or("US").into(), zone, more: false } } }
impl NewPlace {
    fn country_name(&self) -> &'static str { newjob_form::country_name(&self.country).unwrap_or("") }
    /// What every new location has.
    pub fn base(&self, name: &str) -> Value { json!({ "name": name, "country": self.country_name(), "country_code": self.country, "timezone": self.zone }) }
    pub fn choices(&mut self, ui: &mut Ui) {
        let countries: Vec<(String, &str)> = newjob_form::countries().collect();
        let was = self.country.clone();
        controls::row(ui, "Country", |ui| controls::choice(ui, "Country", &mut self.country, &countries, scaled(220.0)));
        let mut all = newjob_form::zones(&self.country);
        // Another country has other time zones: the one of before cannot stay.
        if self.country != was && let Some(z) = all.first() { self.zone = z.0.clone() }
        if !all.iter().any(|z| z.0 == self.zone) { all.push((self.zone.clone(), newjob_form::zone_name(&self.country, &self.zone))) }
        let zones: Vec<(String, &str)> = all.iter().map(|z| (z.0.clone(), z.1.as_str())).collect();
        controls::row(ui, "Time zone", |ui| controls::choice(ui, "Time zone", &mut self.zone, &zones, scaled(220.0)));
    }
    pub fn says(&self) -> String { format!("{}, {} time", self.country_name(), newjob_form::zone_name(&self.country, &self.zone)) }
}
/// The time zone of this computer. By its name where the system has one, else by the hours in winter.
fn zone_here() -> String {
    if let Some(z) = std::fs::read_link("/etc/localtime").ok().and_then(|p| p.to_str().and_then(|p| p.split_once("zoneinfo/")).map(|p| p.1.to_string())).filter(|z| z.contains('/')) { return z }
    use chrono::{Offset, TimeZone};
    let hours = chrono::Local.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).earliest().map_or(-6, |t| t.offset().fix().local_minus_utc() / 3600);
    match hours { -5 => "America/New_York", -7 => "America/Denver", -8 => "America/Los_Angeles", -9 => "America/Anchorage", -10 => "Pacific/Honolulu", -4 => "America/Halifax", 0 => "Europe/London", 1 => "Europe/Berlin", _ => "America/Chicago" }.into()
}

impl Takeover {
    /// The first question that has no answer yet, or the road.
    pub(super) fn ask_next(&mut self) {
        let c = &self.case;
        let p = if c.mine.is_none() { Mine } else if c.mine == Some(true) && c.place.is_empty() { Which } else if c.new_owner.is_none() { Owner } else if c.control4.is_none() { Control4 } else if c.asks_can() && c.can.is_none() { Can } else { Road };
        if p == Which { self.pick = Pick::Mine }
        if p == Road { self.advice = Kept::default() }
        self.go(p);
    }
    pub(super) fn mine_page(&mut self, ui: &mut Ui, cx: &mut Cx) {
        para(ui, "Make a system yours that another dealer looked after. I'll ask a few questions and then show only what you need.");
        ui.add_space(4.0);
        // What was begun comes first: nobody should begin it a second time.
        let jobs: Vec<JobRow> = self.all.now.iter().flat_map(|a| a.jobs.clone()).collect();
        for j in &jobs { if way(ui, Icon::History, &format!("Go on with {}", job_name(j)), job_says(j)) { return self.go_on(&j.job) } }
        if self.owner.kept(cx) && way(ui, Icon::History, "Go on with the new homeowner", "The controller and the gear go to the new owner's own customer") { return self.go_on_owner(cx) }
        let chose = self.waiting.now.as_ref().map_or(0, |w| w.waiting.len());
        if chose > 0 && way(ui, Icon::Users, &format!("{} chose you", count(chose as i64, "customer", "customers")), if chose == 1 { "Accept him or say no. Nobody has to drive there" } else { "Accept them or say no. Nobody has to drive there" }) { return self.look_at(ANYWHERE, Wait) }
        if !jobs.is_empty() || chose > 0 { ui.add_space(6.0) }
        head(ui, "Is this system already on your OvrC list?");
        if way(ui, Icon::Blocked, "No, another dealer has it", "") { self.case = Case { mine: Some(false), ..Default::default() }; return self.ask_next() }
        if way(ui, Icon::Ok, "Yes, it is on my list", "") || way(ui, Icon::Search, "I'm not sure. Look for it", "Searches your own customers by name and street") { self.case = Case { mine: Some(true), ..Default::default() }; self.find.clear(); return self.ask_next() }
        ui.add_space(4.0);
        if controls::link(ui, "Only one or two devices belong to somebody else").clicked() { (self.others_at, self.pick) = (String::new(), Pick::Single); self.find.clear(); self.go(Single) }
        if controls::link(ui, "Look what Control4 still wants for my customers").clicked() { self.needs_at.clear(); self.go(Still) }
    }
    /// One of his own locations, by the name of the customer, the location or the street.
    pub(super) fn which_page(&mut self, ui: &mut Ui, cx: &mut Cx, customers: Option<&Customers>) {
        head(ui, match self.pick { Pick::Place => "Where does your Pro device go?", Pick::NewHome => "Which location is the new owner's?", _ => "Which one is it?" });
        if self.pick == Pick::Place { quiet(ui, "Take a location with nothing in it. Your Pro device has to be the only device there.") }
        if let Some(id) = self.locations(ui, customers) {
            match self.pick {
                Pick::Mine => { self.case.place = id; self.ask_next() }
                Pick::Place => { self.go(Place); self.want(cx, Doing::new("takeover_use", json!({ "location": id }))) }
                Pick::NewHome => { self.owner.to = id; self.go(New) }
                Pick::Single => {}
            }
            return;
        }
        if self.pick == Pick::Mine {
            ui.add_space(4.0);
            if way(ui, Icon::Blocked, "It is not on my list", "Then another dealer has it") { self.case = Case { mine: Some(false), ..Default::default() }; self.ask_next() }
        }
    }
    /// The field and the list. The id of the location that was clicked.
    pub(super) fn locations(&mut self, ui: &mut Ui, customers: Option<&Customers>) -> Option<String> {
        let Some(all) = customers else { states::note(ui, Icon::Info, "Your customers are still being read."); return None };
        let w = ui.available_width();
        crate::room::search(ui, &mut self.find, "Find one of your locations", w);
        let words: Vec<String> = self.find.to_lowercase().split_whitespace().map(str::to_string).collect();
        let mut found: Vec<(String, String, String)> = all.customers.iter().flat_map(|c| c.locations.iter().map(move |l| (title(&c.name, &l.name), l.address.clone(), l.id.clone()))).filter(|(t, a, _)| { let t = format!("{t} {a}").to_lowercase(); words.iter().all(|w| t.contains(w)) }).collect();
        found.sort_by(|a, b| kit::table::natural(&a.0, &b.0));
        if found.is_empty() { controls::hint(ui, "None of your locations has these words."); return None }
        let mut pick = None;
        egui::ScrollArea::vertical().id_salt("takeover locations").max_height(scaled(200.0)).auto_shrink([false, true]).show(ui, |ui| {
            for (t, a, id) in &found { if way(ui, Icon::Site, t, a) { pick = Some(id.clone()) } }
        });
        pick
    }
    pub(super) fn owner_page(&mut self, ui: &mut Ui) {
        head(ui, "Is the owner still the same?");
        if way(ui, Icon::Account, "Same owner", "He only wants another dealer") { self.case.new_owner = Some(false); return self.ask_next() }
        if way(ui, Icon::Users, "New owner", "Somebody else moved in. The old owner's Control4 account does not pass to him") { self.case.new_owner = Some(true); self.ask_next() }
    }
    pub(super) fn control4_page(&mut self, ui: &mut Ui) {
        head(ui, "Is there a Control4 controller?");
        if way(ui, Icon::Controller, "Yes, Control4", "") { self.case.control4 = Some(true); return self.ask_next() }
        if way(ui, Icon::Network, "No Control4", "Only network gear, cameras, outlets and the like") { self.case.control4 = Some(false); self.ask_next() }
    }
    pub(super) fn can_page(&mut self, ui: &mut Ui) {
        head(ui, "How do you want to do it?");
        if way(ui, Icon::Site, "At the house, with my hub", "You are there or drive there, with an OvrC-300 or another Pro device of yours. It works also when he cannot sign in himself") { self.case.can = Some(false); return self.ask_next() }
        if way(ui, Icon::Phone, "He chooses you in his Control4 app", "Nobody has to drive there. He needs his own Control4 email and password for it") { self.case.can = Some(true); self.ask_next() }
    }

    pub(super) fn road_page(&mut self, ui: &mut Ui, a: &mut Option<Act>) {
        let Some(advice) = self.advice.now.clone() else { if waits(ui, &self.advice, "Looking which way fits...") { self.advice.again() } return };
        let (title, begin): (&str, Option<(&'static [(Page, &'static str)], Page)>) = match advice.road.as_str() {
            "site" | "site_then_owner" => ("You do it at the house", Some((SITE, Bring))),
            "anywhere" => ("The customer chooses you", Some((ANYWHERE, Tell))),
            "owner" => ("It gets a new owner", Some((OWNER, Overview))),
            "details" => ("It gets a new customer", Some((DETAILS, Overview))),
            _ => ("There is nothing to take over", None),
        };
        head(ui, title);
        para(ui, &advice.why);
        ui.add_space(4.0);
        match advice.road.as_str() {
            "site" | "site_then_owner" => {
                controls::heading(ui, "What it takes");
                points(ui, Icon::Hub, &["A Pro device that is yours, best an OvrC-300 hub. It has to be in a location of yours before you plug it in at the house. The next steps do that with you."]);
                points(ui, Icon::Clock, &["The search of the house takes up to 20 minutes."]);
                points(ui, Icon::Account, &["The owner has asked you to do this. The other dealer is told."]);
                controls::heading(ui, "What comes over");
                points(ui, Icon::Ok, &["The whole location with its devices, their settings and notes, the homeowner's OvrC Connect users, the Control4 account, and the settings of Wi-Fi, MoIP and Luma."]);
                points(ui, Icon::Remove, &["Notifications do not: you choose them again. Device passwords stay what they were, so you may not know them."]);
                states::note(ui, Icon::Warning, "Taking it over cannot be undone from here. You are asked twice before it happens: before the search, and before the house becomes yours. Until the search starts you can stop at any step.");
                if advice.road == "site_then_owner" { states::note(ui, Icon::Info, "After that come the steps for the new owner. They begin when the house is yours.") }
            }
            "anywhere" => { points(ui, Icon::Info, &["He does it himself with a few clicks, and you send him the steps.", "Then he stands here, and you accept him.", "If the old dealer never gave him his account, it does not work. Then you do it at the house: nothing is lost by trying."]); }
            "nothing" => {
                para(ui, "If something does not work all the same, look what Control4 still wants for it.");
                let l = self.case.place.clone();
                if controls::link(ui, "Look what Control4 still wants").clicked() { self.needs_at = l.clone(); self.go(Still); return }
                *a = act("Open this location", move |t, _| { t.out.place = Some(l); t.close() });
            }
            _ => { para(ui, "The programming stays on the controller. You see each step before it is done."); }
        }
        if let Some((road, first)) = begin {
            let both = advice.road == "site_then_owner";
            *a = act("Begin", move |t, cx| {
                t.then_owner = both;
                if road == SITE { (t.job, t.at) = (None, None); t.state = Kept::default(); t.place = NewPlace { name: t.about.as_ref().map(|a| a.name.chars().take(30).collect::<String>().trim().to_string()).unwrap_or_default(), ..Default::default() }; }
                if road == OWNER || road == DETAILS { let l = t.case.place.clone(); t.owner.begin(cx, &l, road == OWNER) }
                t.look_at(road, first);
            });
        }
    }

    /// Single devices of somebody else. Only shown: the program does not move them yet.
    pub(super) fn single_page(&mut self, ui: &mut Ui, customers: Option<&Customers>) {
        head(ui, "Devices that belong somewhere else");
        if self.others_at.is_empty() {
            para(ui, "In which location of yours are they plugged in?");
            if let Some(id) = self.locations(ui, customers) { (self.others, self.others_at) = (Kept::default(), id) }
            return;
        }
        let Some(o) = &self.others.now else { if waits(ui, &self.others, "Asking OvrC...") { self.others.again() } return };
        if o.devices.is_empty() { states::note(ui, Icon::Ok, "OvrC sees no device of somebody else in this location.") }
        for d in &o.devices { controls::row(ui, some(&d.model, "Device"), |ui| ui.add(egui::Label::new(if d.at.is_empty() { d.mac.clone() } else { format!("{}, in \"{}\"", d.mac, d.at) }).wrap())); }
        if !o.devices.is_empty() { states::note(ui, Icon::Info, "The program shows them, and does not move them yet. OvrC's own page does it: open the location there, and claim the device. Names, notes and logs do not come along.") }
        if controls::link(ui, "Another location").clicked() { self.others_at.clear() }
    }
}

/// The name of a remembered takeover.
pub fn job_name(j: &JobRow) -> String { j.place.as_ref().map_or("a takeover that was begun".into(), |p| { let n = some(&p.customer, &p.name); format!("\"{}\"", n.strip_prefix("Takeover, ").unwrap_or(n)) }) }
/// Where it stands, as far as this computer knows without asking.
pub fn job_says(j: &JobRow) -> &'static str {
    if j.proven { "The house is yours. Something is left to do and to tidy up" } else if j.finished_at > 0 { "It was asked for, and has to show up on your list" } else if j.searched_at > 0 { "The house was searched, or is being searched" } else { "Not searched yet" }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_last_question_is_only_asked_when_it_matters() {
        let c = |mine, new_owner, control4| Case { mine: Some(mine), place: if mine { "x".into() } else { String::new() }, new_owner: Some(new_owner), control4: Some(control4), can: None };
        assert!(c(false, false, true).asks_can() && !c(false, false, true).whole());
        for x in [c(true, false, true), c(false, true, true), c(false, false, false), c(true, true, true)] { assert!(!x.asks_can() && x.whole(), "{x:?}") }
        assert!(!Case { place: String::new(), ..c(true, true, true) }.whole(), "which one it is has to be known");
    }
    #[test]
    fn another_country_brings_its_own_time_zones() {
        assert_eq!((newjob_form::country_of("Europe/Berlin"), newjob_form::country_of("America/Phoenix"), newjob_form::country_of("America/Boise")), (Some("DE"), Some("US"), None));
        let p = NewPlace { country: "US".into(), zone: "America/Boise".into(), ..Default::default() };
        assert_eq!((p.says().as_str(), &p.base("x")["timezone"]), ("United States, America/Boise time", &json!("America/Boise")));
    }
    #[test]
    fn this_computer_has_a_time_zone() { assert!(zone_here().contains('/')); }
}
