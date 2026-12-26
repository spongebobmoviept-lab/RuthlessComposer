//! On site: the temporary place, the Pro device, the search, the house, and tidying up.
use super::*;
use crate::list::ago;

/// OvrC speaks of 20 minutes at most.
const SEARCH: i64 = 20;
/// Before that the engine does not ask for the house a second time.
const AGAIN: i64 = 10;
/// As long as OvrC lets the name of a device be.
const DEVICE_NAME: usize = 31;
/// So often it is asked whether the button of a controller was pressed.
const BUTTON: Duration = Duration::from_secs(3);
/// How the name of a customer begins that is only made for a takeover.
const TEMPORARY: &str = "Takeover, ";
/// What can be brought, as Snap One names it.
const PRO: &[&str] = &["OvrC-300 and OvrC-100 hubs", "Araknis routers 110, 110W, 220, 310 and 520", "Control4 EA, CA and CORE controllers on OS 3.3.3 or newer", "ihiji APP-750, 2000 and 2100", "Pakedge WR-1, NK-1, RK-1 and RT-3100"];

fn now() -> i64 { chrono::Utc::now().timestamp_millis() }
/// Whole minutes since then.
fn minutes(at: i64) -> i64 { ((now() - at) / 60_000).max(0) }

/// The page on which a takeover stands. `there`: somebody said that the Pro device is at the customer's house. That it is online says nothing about where.
pub fn page_of(s: &State, there: bool) -> Page {
    match s.step.as_str() {
        "ready" if !there => Plug,
        "place" => Place, "device" => Device, "plug_in" | "update" | "scanning" | "running" => Plug,
        "ready" | "searching" | "unclear" | "nothing" => Search,
        "found" | "finishing" => Take, "finished" | "moved" => if s.tidy.device || s.tidy.location || s.tidy.customer { Tidy } else { Left },
        _ => Tidy,
    }
}

/// The Pro device that is looked up by the number on its label.
#[derive(Default)]
pub struct HubForm { by_mac: bool, mac: String, asking: bool, hub: Option<Result<Hub, String>>, number: String, name: String, next: Option<Instant>, since: Option<Instant>, looking: bool, pressed: bool, button_says: String }
impl HubForm {
    pub fn found(&mut self, r: AreaResult) {
        self.asking = false;
        let r = r.and_then(read::<Hub>).map_err(|e| oops(&e));
        if let Ok(h) = &r { self.name = some(&h.name, &h.model).chars().take(DEVICE_NAME).collect(); (self.since, self.next, self.pressed) = (Some(Instant::now()), None, false) }
        self.number.clear();
        self.hub = Some(r);
    }
    pub fn pressed(&mut self, r: AreaResult) {
        self.looking = false;
        match r.and_then(read::<Button>) { Ok(b) => (self.pressed, self.button_says) = (self.pressed || b.ready == Some(true), b.says), Err(e) => self.button_says = oops(&e) }
    }
    pub fn anew(&mut self) { (self.asking, self.looking) = (false, false) }
    fn free(&self) -> Option<&Hub> { self.hub.as_ref()?.as_ref().ok().filter(|h| h.whose == "free") }
    fn by_button(&self) -> bool { self.free().is_some_and(|h| !h.attempt.is_empty() && h.ways.iter().any(|w| w == "button")) }
    fn by_number(&self) -> bool { self.free().is_some_and(|h| h.ways.iter().any(|w| w == "number")) }
    /// The button of a controller has only some minutes.
    fn over(&self) -> bool { self.free().is_some_and(|h| h.timeout > 0 && self.since.is_some_and(|t| t.elapsed().as_secs() as i64 >= h.timeout)) }
    /// Every few seconds: was the button of the controller pressed?
    pub fn button_due(&mut self) -> Option<Value> {
        if self.pressed || self.looking || self.over() || !self.by_button() || self.next.is_some_and(|t| Instant::now() < t) { return None }
        (self.next, self.looking) = (Some(Instant::now() + BUTTON), true);
        let h = self.free()?;
        Some(json!({ "mac": h.mac, "attempt": h.attempt }))
    }
}

impl Takeover {
    fn state(&self) -> Option<&State> { self.state.now.as_ref() }
    fn job_id(&self) -> String { self.job.clone().unwrap_or_default() }
    /// "OvrC-300", or what stands for it.
    fn temporary_customer(&self) -> String { self.state().and_then(|s| s.place.as_ref()).map_or(String::new(), |p| p.customer.clone()) }
    /// He looks back at a step that is done.
    fn done_before(&self, ui: &mut Ui, p: Page, text: &str, a: &mut Option<Act>) -> bool {
        if !self.behind(p) { return false }
        states::note(ui, Icon::Ok, text);
        *a = act("Next", |t, _| t.next());
        true
    }
    /// The state is not there yet, or could not be read now.
    fn no_state(&mut self, ui: &mut Ui) -> bool {
        if self.state.now.is_none() { if waits(ui, &self.state, "Asking OvrC how far it is...") { self.state.again() } return true }
        if let Some(e) = &self.state.error { let (title, text) = trouble(e); states::note(ui, Icon::Warning, &format!("{title}. {text} What stands here is from before.")) }
        false
    }

    pub(super) fn bring_page(&mut self, ui: &mut Ui, a: &mut Option<Act>) {
        head(ui, "Bring one Pro device that is yours");
        states::note(ui, Icon::Warning, "Do not plug it in at the house yet. First it has to sit in a location of yours. A router or a controller that is plugged in before that can land in the other dealer's account by itself.");
        ui.add_space(2.0);
        points(ui, Icon::Hub, &["Best is an OvrC-300 hub: it stays yours when it is plugged in, and never lands in the other dealer's account by itself."]);
        egui::CollapsingHeader::new("Which devices can do it").id_salt("takeover pro devices").show(ui, |ui| points(ui, Icon::Check, PRO));
        points(ui, Icon::Key, &["Its MAC address and its service tag or serial number. Both stand on its label. Take a picture of the label."]);
        points(ui, Icon::Cloud, &["Internet for this computer, also at the house."]);
        ui.add_space(4.0);
        quiet(ui, "The next two steps can be done in the office. You can close this window after them and go on at the house.");
        let mut can = true;
        match &self.ready.now {
            Some(r) => {
                if !r.company { can = false; states::note(ui, Icon::Error, "OvrC does not say which company you belong to, so no customer can be made. Look on OvrC's own page whether your account belongs to your company.") }
                match r.certified { Some(true) => states::note(ui, Icon::Ok, "OvrC knows your Control4 certification."), Some(false) => states::note(ui, Icon::Warning, &r.certified_says), None => {} }
            }
            None => if waits(ui, &self.ready, "Looking at your OvrC account...") { self.ready.again() },
        }
        *a = act("Next", |t, _| t.next()).map(|a| a.only(can, "OvrC does not say which company you belong to"));
    }

    pub(super) fn place_page(&mut self, ui: &mut Ui, a: &mut Option<Act>) {
        head(ui, "Make a temporary customer for your device");
        if self.done_before(ui, Place, &format!("The temporary customer is there: \"{}\".", self.temporary_customer()), a) { return }
        // It was sent once, and nobody knows whether he is there.
        if self.job.is_some() && self.state().is_some_and(|s| s.temporary) {
            states::note(ui, Icon::Warning, &self.state().map(|s| s.says.clone()).unwrap_or_default());
            if way(ui, Icon::Search, "He is on my list", "Choose him, and go on with him") { return self.pick_place() }
            if way(ui, Icon::Add, "He is not there. Make him again", "") { self.forget_then_new() }
            return;
        }
        para(ui, "Your Pro device needs a location of its own until the house is yours. It is deleted at the end. It has no email address, so nobody gets a mail.");
        ui.add_space(4.0);
        entry(ui, "Name of the house", &mut self.place.name, "");
        quiet(ui, "Only for you, so that you know him again: the name of the house, the family or the street.");
        if self.place.more { self.place.choices(ui) } else {
            let says = self.place.says();
            controls::row(ui, "Where it is", |ui| { ui.label(&says); if controls::link(ui, "Change").clicked() { self.place.more = true } });
        }
        let name = self.place.name.trim().to_string();
        if !name.is_empty() { quiet(ui, &format!("He will stand on your list as \"{TEMPORARY}{name}\".")) }
        ui.add_space(4.0);
        if controls::link(ui, "I have an empty location for it already").clicked() { self.pick_place() }
        // OvrC takes 40 letters, and "Takeover, " is ten of them.
        let long = name.chars().count() > 30;
        let args = json!({ "first": "Takeover", "last": name, "display": format!("{TEMPORARY}{name}"), "temporary": true, "place": self.place.base("Temporary") });
        *a = act("Make it...", move |t, cx| t.want(cx, Doing::new("customer_new", args))).map(|a| a.only(!name.is_empty() && !long, if long { "The name is too long. 30 letters at most" } else { "Type the name of the house first" }));
    }
    fn pick_place(&mut self) { self.pick = Pick::Place; self.find.clear(); self.go(Which) }
    /// The old note is of no use: nothing was made.
    fn forget_then_new(&mut self) { self.forget = self.job.take(); (self.state, self.at) = (Kept::default(), None) }

    pub(super) fn device_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        head(ui, "Which Pro device do you bring?");
        if self.done_before(ui, Device, "Your Pro device is in the temporary location.", a) { return }
        if self.no_state(ui) { return }
        let job = self.job_id();
        if !self.hub.by_mac {
            let Some(inv) = &self.inventory.now else {
                if waits(ui, &self.inventory, "Reading your inventory...") { self.inventory.again() }
                if controls::link(ui, "Type the MAC address from the label").clicked() { self.hub.by_mac = true }
                return;
            };
            let pro: Vec<Own> = inv.devices.iter().filter(|d| d.pro != Some(false) && !d.mac.is_empty()).cloned().collect();
            let others = inv.devices.iter().filter(|d| d.pro == Some(false)).count();
            if pro.is_empty() { states::note(ui, Icon::Info, "There is no Pro device in your OvrC inventory.") } else { para(ui, "From your inventory:") }
            for d in &pro { if way(ui, Icon::Hub, some(&d.name, &d.model), &[d.model.as_str(), &d.mac].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")) { self.want(cx, Doing::new("hub_claim", json!({ "mac": d.mac, "job": job }))) } }
            if others > 0 { quiet(ui, &format!("{} in your inventory cannot do it, so {} not shown.", count(others as i64, "other device", "other devices"), if others == 1 { "it is" } else { "they are" })) }
            ui.add_space(4.0);
            if way(ui, Icon::Key, "Another one: type its MAC address", "It stands on the label, like 00:0F:FF:12:34:56") { self.hub.by_mac = true }
            return;
        }
        let mut find = false;
        controls::row(ui, "MAC address", |ui| {
            let r = controls::named(controls::field(ui, &mut self.hub.mac, "", scaled(200.0)), "MAC address");
            let whole = self.hub.mac.chars().filter(char::is_ascii_hexdigit).count() == 12;
            find = controls::button_with(ui, Icon::Search, "Look it up", Tone::Normal, whole && !self.hub.asking, "A MAC address has twelve digits, 0 to 9 and A to F").clicked() || whole && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if self.hub.asking { states::busy(ui) }
        });
        quiet(ui, "It stands on the label, like 00:0F:FF:12:34:56.");
        if find { self.came = None; (self.hub.hub, self.hub.asking) = (None, true); let m = self.hub.mac.trim().to_string(); self.read(cx, Todo::Find, "hub_find", json!({ "mac": m, "job": job })) }
        match self.hub.hub.clone() {
            None => {}
            Some(Err(t)) => states::note(ui, Icon::Error, &t),
            Some(Ok(h)) => self.hub_found(ui, h, job, a),
        }
        ui.add_space(4.0);
        if controls::link(ui, "Choose from my inventory instead").clicked() { self.hub = HubForm::default() }
    }
    /// What OvrC says about the device with this MAC address, and how to go on.
    fn hub_found(&mut self, ui: &mut Ui, h: Hub, job: String, a: &mut Option<Act>) {
        controls::row(ui, "It is", |ui| ui.add(egui::Label::new(RichText::new([some(&h.name, "a device"), &h.model].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")).font(body_medium())).wrap()));
        if h.pro == Some(false) { return states::note(ui, Icon::Error, "This is no Pro device, so it cannot search a house. Take one of those that step 1 names.") }
        if h.can_move == Some(false) { return states::note(ui, Icon::Error, &format!("OvrC does not let this one be moved, so take another. {}", h.why_not)) }
        let use_it = |more: Value| { let mut args = json!({ "mac": h.mac, "job": job }); for (k, v) in more.as_object().into_iter().flatten() { args[k.as_str()] = v.clone() } act("Use this device...", move |t, cx| t.want(cx, Doing::new("hub_claim", args))) };
        match h.whose.as_str() {
            "someone_else" => states::note(ui, Icon::Error, "It belongs to somebody else, so it cannot be used. Look at the label again, or take another device."),
            "inventory" => { states::note(ui, Icon::Ok, "It is in your inventory."); *a = use_it(json!({})) }
            "yours" => {
                states::note(ui, Icon::Warning, &format!("It is at a customer of yours now: {}. If it still works there, that house loses it.", some(&title(&h.at.customer, &h.at.location), "OvrC does not say which")));
                *a = use_it(json!({}));
            }
            "free" if self.hub.by_number() || self.hub.by_button() => {
                let name = self.hub.name.trim().to_string();
                if self.hub.by_number() {
                    para(ui, "Nobody has it yet. Show that it is yours, with the number on its label:");
                    entry(ui, "Service tag or serial", &mut self.hub.number, "");
                    let n = self.hub.number.trim().to_string();
                    let ok = !n.is_empty();
                    *a = use_it(json!({ "number": n, "name": name })).map(|a| a.only(ok, "Type the number on the label first"));
                } else if self.hub.pressed {
                    states::note(ui, Icon::Ok, "The button was pressed.");
                    *a = use_it(json!({ "attempt": h.attempt, "name": name }));
                } else if self.hub.over() {
                    states::note(ui, Icon::Warning, "The time for the button is over. Look the device up again, then press its button.");
                } else {
                    states::note(ui, Icon::Target, "Nobody has it yet. Press the ID button of the controller now. It has to have power and internet, here where you are, not at the customer's house.");
                    ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, some(&self.hub.button_says, "Waiting for the button...")); });
                }
                entry(ui, "Name in OvrC", &mut self.hub.name, "");
            }
            _ => states::note(ui, Icon::Warning, &h.says),
        }
    }

    pub(super) fn plug_page(&mut self, ui: &mut Ui, a: &mut Option<Act>) {
        let s = self.state().cloned().unwrap_or_default();
        if self.behind(Plug) {
            head(ui, "Your Pro device is at the customer's house");
            states::note(ui, Icon::Ok, "It is online, and you said that it is plugged in there.");
            if s.step == "ready" && controls::link(ui, "No, it is not there yet").clicked() { (self.there, self.at) = (false, Some(Plug)); return }
            return *a = act("Next", |t, _| t.next());
        }
        if self.state.now.is_some() && s.step == "ready" { return self.where_page(ui, &s) }
        head(ui, "Now plug it in at the customer's house");
        if self.no_state(ui) { return }
        points(ui, Icon::Site, &["Take it to the house. You can close this window until you are there. In the tab OvrC, press \"Go on\"."]);
        points(ui, Icon::Ethernet, &["Plug it into the main switch or the router of the customer, not into a guest network."]);
        points(ui, Icon::Power, &["Give it power, and some minutes."]);
        points(ui, Icon::Camera, &["Are cameras plugged into the recorder itself? Put them on a PoE switch for the search, or OvrC does not see them."]);
        ui.add_space(6.0);
        states::note(ui, if s.step == "update" { Icon::Warning } else { Icon::Pending }, &s.says);
        self.watching(ui, "I'm watching for it.", a);
    }
    /// It is online, and nobody knows where. The next step searches the network it is in, so a person says it.
    fn where_page(&mut self, ui: &mut Ui, s: &State) {
        head(ui, "Is it plugged in at the customer's house now?");
        states::note(ui, Icon::Ok, &where_seen(&s.online_at));
        para(ui, "The next step searches the network it is plugged into. In your office, or at another customer's, that would be the wrong one.");
        ui.add_space(4.0);
        if way(ui, Icon::Site, "Yes, it is at the customer's house", "Go on to the search. It asks before it starts") {
            self.there = true;
            return self.go_where_it_is();
        }
        ui.add_space(4.0);
        controls::heading(ui, "Not yet?");
        points(ui, Icon::Clock, &["Take it to the house. You can close this window until you are there. In the tab OvrC, press \"Go on\"."]);
        points(ui, Icon::Ethernet, &["Plug it into the main switch or the router of the customer, not into a guest network, and give it some minutes."]);
        points(ui, Icon::Camera, &["Are cameras plugged into the recorder itself? Put them on a PoE switch for the search, or OvrC does not see them."]);
    }
    fn go_where_it_is(&mut self) { if let Some(p) = self.state().map(|s| page_of(s, self.there)) { self.at = Some(p); self.go(p) } }
    /// It looks again by itself. The button is for those who do not want to wait.
    fn watching(&self, ui: &mut Ui, text: &str, a: &mut Option<Act>) {
        ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, &format!("{text} It looks every 15 seconds.")); });
        *a = act("Look now", |t, _| t.state.again()).map(|a| a.tone(Tone::Normal).only(!self.state.busy(), "It is looking"));
    }

    pub(super) fn search_page(&mut self, ui: &mut Ui, a: &mut Option<Act>) {
        let s = self.state().cloned().unwrap_or_default();
        head(ui, match s.step.as_str() { "searching" => "Searching the house", "nothing" => "Nothing was found", _ => "Search the house" });
        if self.done_before(ui, Search, "The house was searched.", a) { return }
        if self.no_state(ui) { return }
        let job = self.job_id();
        let search = move |text: &str| act(text, move |t, cx| t.want(cx, Doing::new("takeover_start", json!({ "job": job })))).map(|a| a.tone(Tone::Danger));
        match s.step.as_str() {
            "searching" => {
                let gone = minutes(s.searched_at);
                bar(ui, gone as f32 / SEARCH as f32);
                para(ui, &if gone <= SEARCH { format!("{gone} of up to {SEARCH} minutes.") } else { format!("{gone} minutes. OvrC speaks of {SEARCH}.") });
                para(ui, &s.says);
                points(ui, Icon::Power, &["Leave your Pro device plugged in until the end."]);
                controls::heading(ui, "Found so far");
                if s.found.is_empty() { controls::hint(ui, "Nothing yet."); }
                for f in &s.found { controls::row(ui, some(&f.name, "A location without a name"), |ui| ui.label(share(f))); }
                self.watching(ui, "", a);
            }
            "nothing" => {
                states::note(ui, Icon::Warning, some(&s.says, "Nothing of another dealer found on this network."));
                if !s.moved.is_empty() { states::note(ui, Icon::Info, &format!("OvrC put {} into the temporary location: {}.", count(s.moved.len() as i64, "device", "devices"), s.moved.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", "))) }
                para(ui, "Look at these, then search again:");
                points(ui, Icon::Help, &["Is your Pro device in the customer's main network, and not in a guest network?", "Is the gear of the other dealer switched on and online?", "Did the other dealer use OvrC here at all? If not, there is nothing to take over: add the devices to a location of yours."]);
                *a = search("Search again...");
            }
            "unclear" => {
                states::note(ui, Icon::Warning, &s.says);
                if s.slow { *a = search("Search again...") } else { self.watching(ui, "", a) }
            }
            _ => {
                states::note(ui, Icon::Ok, "Your Pro device is online, and you said that it is at the customer's house.");
                para(ui, "OvrC now looks for everything another dealer has on this network. That takes up to 20 minutes. After that you see what it found, and choose.");
                states::note(ui, Icon::Error, "From here on it cannot be undone. OvrC says it may start moving devices during the search, and the other dealer is told. The program asks once more before it starts.");
                points(ui, Icon::Account, &["The owner of this house has asked you to do this."]);
                points(ui, Icon::Site, &["You are at the right house. In the network of another customer of yours, OvrC could take his devices, too."]);
                points(ui, Icon::Power, &["As much of the other dealer's gear as possible is switched on. OvrC wants to find at least 30% of a location."]);
                *a = search("Search the house...");
            }
        }
    }

    pub(super) fn take_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        let s = self.state().cloned().unwrap_or_default();
        let job = self.job_id();
        if s.step == "finishing" {
            head(ui, "Waiting for the house");
            states::note(ui, Icon::Warning, &s.says);
            for h in &s.arrived { controls::row(ui, "New on your list", |ui| if controls::link(ui, &title(&h.customer.name, &h.name)).clicked() { self.out.place = Some(h.id.clone()) }); }
            let at = self.all.now.iter().flat_map(|a| &a.jobs).find(|j| j.job == job).map_or(0, |j| j.finished_at);
            if at > 0 { controls::hint(ui, &format!("Asked for {}.", ago(at))); }
            para(ui, "Leave your Pro device where it is, and delete nothing on OvrC's page.");
            self.watching(ui, "", a);
            if at > 0 && minutes(at) >= AGAIN {
                para(ui, "It takes longer than it should. Is the house on your list on OvrC's own page? If not, ask for it once more.");
                if !s.chosen.is_empty() { let l = s.chosen.clone(); *a = act("Ask for it again...", move |t, cx| t.want(cx, Doing::new("takeover_finish", json!({ "job": job, "location": l })))).map(|a| a.tone(Tone::Danger)) }
            }
            return;
        }
        if self.done_before(ui, Take, "The house is yours.", a) { return }
        if self.no_state(ui) { return }
        let good: Vec<&Found> = s.found.iter().filter(|f| f.can).collect();
        head(ui, if good.is_empty() { "None of these can be taken over yet" } else { "Which location do you take over?" });
        egui::ScrollArea::vertical().id_salt("takeover found").max_height(scaled(250.0)).auto_shrink([false, true]).show(ui, |ui| for f in &s.found {
            let name = some(&f.name, "A location without a name");
            let on = self.chosen.as_deref() == Some(&f.id) && f.can;
            if card(ui, if f.can { Icon::Site } else { Icon::Blocked }, name, &if f.can { share(f) } else { f.why_not.clone() }, on, f.can) { self.chosen = Some(f.id.clone()) }
            let open = self.unfolded.contains(&f.id);
            if !f.devices.is_empty() && controls::named(controls::link(ui, &if open { "Hide its devices".to_string() } else { format!("Show {}", count(f.devices.len() as i64, "device", "devices")) }), &if open { format!("Hide its devices: {name}") } else { format!("Show {} of {name}", count(f.devices.len() as i64, "device", "devices")) }).clicked() && !self.unfolded.remove(&f.id) { self.unfolded.insert(f.id.clone()); }
            if open { for d in &f.devices { quiet(ui, &format!("{}, {}", some(&d.model, "Device"), some(&d.mac, "no MAC address"))) } }
        });
        if s.found.iter().any(|f| !f.can) {
            states::note(ui, Icon::Info, "To make one possible: switch more of its devices on, put cameras on a PoE switch instead of the recorder, wait until they are online, and search again.");
        }
        let again = Doing::new("takeover_start", json!({ "job": job }));
        if good.is_empty() { *a = act("Search again...", move |t, cx| t.want(cx, again)).map(|a| a.tone(Tone::Danger)); return }
        let chosen = good.iter().find(|f| self.chosen.as_deref() == Some(&f.id)).map(|f| f.id.clone());
        states::note(ui, Icon::Error, "This makes the location yours, and the other dealer loses it. It cannot be undone. The program asks once more before it does it.");
        let (can, l) = (chosen.is_some(), chosen.unwrap_or_default());
        *a = act("Take it over...", move |t, cx| t.want(cx, Doing::new("takeover_finish", json!({ "job": job, "location": l })))).map(|a| a.tone(Tone::Danger).only(can, "Choose the location first"));
        if controls::link(ui, "Something is missing. Search again...").clicked() { self.want(cx, again) }
    }

    pub(super) fn left_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        if self.no_state(ui) { return }
        let s = self.state().cloned().unwrap_or_default();
        let Some(h) = s.house.clone() else { states::note(ui, Icon::Warning, &s.says); return self.watching(ui, "", a) };
        let landed = s.step == "moved";
        head(ui, &if landed { "The gear of the house is yours".to_string() } else { format!("{} is yours", some(&h.name, "The house")) });
        let here = self.gear.now.as_ref().map(|g| g.devices.len() as i64).or_else(|| self.finished.as_ref().and_then(|t| t.devices));
        let should = self.finished.as_ref().and_then(|t| t.expected).filter(|n| *n > 0);
        states::note(ui, Icon::Ok, &format!("It is on your list, under \"{}\"{}.", some(&h.customer.name, "a customer without a name"), here.map_or(String::new(), |n| format!(", with {}", count(n, "device", "devices")))));
        if landed { para(ui, "OvrC put it into the temporary location during the search, so there was nothing to choose. You give the customer and the location their real names in the next step.") }
        if let (Some(n), Some(of)) = (here, should) && n < of { states::note(ui, Icon::Warning, &format!("OvrC spoke of {of} devices, and {n} are here. The others may come in the next minutes. Those that are offline are on the list as well.")) }
        if controls::link(ui, "Show the location").clicked() { self.out.place = Some(h.id.clone()); return self.close() }
        controls::heading(ui, "What Control4 still wants");
        self.needs_of(ui, cx, &h.id);
        controls::heading(ui, "What did not come over");
        points(ui, if self.tells == Some(true) { Icon::Ok } else { Icon::Notification }, &[match self.tells { Some(true) => "Notifications: OvrC tells you when something goes down here.", Some(false) => "Notifications: OvrC does not tell you when something goes down here.", None => "Notifications: choose again whether OvrC tells you when something goes down here." }]);
        ui.horizontal_wrapped(|ui| { ui.add_space(24.0); if controls::link(ui, if self.tells.is_some() { "Change it..." } else { "Choose it now..." }).clicked() { self.out.settings = Some(h.id.clone()) } quiet(ui, "Who else in your company is told, you choose on OvrC's own page."); });
        points(ui, Icon::Key, &["Device passwords: they are what the other dealer made them. Try the ones you need."]);
        points(ui, Icon::Info, &["Links that the other dealer had put on this location for himself.", "Your share of the customer's Connect or Assist plan starts with the second month."]);
        *a = act("Next: tidy up", |t, _| t.next());
    }

    /// Everything the program made for the takeover goes away again, in this order and each after a question of its own.
    pub(super) fn tidy_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        if self.job.is_none() { return states::note(ui, Icon::Ok, "There is nothing to tidy up.") }
        if self.no_state(ui) { return }
        let s = self.state().cloned().unwrap_or_default();
        let (job, house) = (self.job_id(), s.house.clone());
        head(ui, if house.is_some() { "Tidy up" } else { "Give this takeover up" });
        match s.step.as_str() {
            "finishing" => { states::note(ui, Icon::Warning, "The house is not on your list yet. Nothing gets deleted until it is."); return self.watching(ui, "", a) }
            "searching" => { states::note(ui, Icon::Warning, "The search is still running. Wait until it is done. The program knows no way to stop it."); return self.watching(ui, "", a) }
            _ => {}
        }
        if house.is_none() {
            para(ui, "This puts away what was made for it. No house was taken over with it.");
            if s.searched_at > 0 { states::note(ui, Icon::Warning, "The house was searched, and OvrC says that it may move devices during a search. Giving it up does not bring them back. Look on your list whether some are there.") }
        }
        let step = |what: &str| Doing::new("takeover_cleanup", json!({ "job": job, "do": what }));
        let t = s.tidy.clone();
        let device_gone = t.device || self.stays || s.device.is_empty();
        // What else in the house can be its Pro device. Nothing: the list was not read yet.
        let pro: Option<Vec<String>> = self.gear.now.as_ref().filter(|_| house.is_some()).map(|g| g.devices.iter().filter(|d| d.id != s.device && ["CONTROL4", "HUB", "ROUTER_HUB"].iter().any(|k| d.is(k))).map(|d| d.label().to_string()).collect());
        // The search itself put the gear into the temporary location: that is his house now, and nothing of it goes away.
        let landed = s.step == "moved";
        let mut want = None;
        let mut n = 0;
        let mut row = |ui: &mut Ui, done: bool, title: &str, text: &str, buttons: &mut dyn FnMut(&mut Ui)| {
            n += 1;
            controls::card(ui, "", |ui| {
                ui.horizontal(|ui| {
                    if done { Icon::Ok.show_with(ui, sizes().icon, colors().ok); } else { ui.label(RichText::new(format!("{n}.")).font(body_medium())); }
                    ui.add(egui::Label::new(RichText::new(title).font(body_medium()).color(if done { colors().muted } else { colors().strong })).wrap());
                });
                if !done { if !text.is_empty() { quiet(ui, text) } ui.horizontal_wrapped(|ui| buttons(ui)); }
            });
        };
        let own = !s.temporary;
        if let Some(h) = &house {
            let has = match pro.as_deref() { None => "Does it go home with you, or does it stay as the Pro device of this house?".to_string(), Some([]) => "This house has no other Pro device. Without one, OvrC sees much less there. Leave yours, or bring another one later.".into(), Some([a, ..]) => format!("The house has {a} as well, so OvrC goes on seeing it without yours.") };
            row(ui, device_gone, if self.stays { "Your Pro device stays in the house" } else { "Your Pro device" }, &has, &mut |ui| {
                if controls::button(ui, Icon::Hub, "Back into my inventory...").clicked() { want = Some(step("device")) }
                if controls::button(ui, Icon::Site, "It stays here...").clicked() { want = Some(Doing::new("device_move", json!({ "device": s.device, "location": h.id }))) }
            });
        } else {
            row(ui, device_gone, "Your Pro device", "It goes out of the temporary location.", &mut |ui| if controls::button(ui, Icon::Hub, "Back into my inventory...").clicked() { want = Some(step("device")) });
        }
        // Only a Pro device in the house can look, and it is no part of being done.
        let can_scan = t.can_scan.unwrap_or(self.stays || pro.as_ref().is_some_and(|p| !p.is_empty()));
        if house.is_some() && device_gone && (can_scan || t.scan) {
            row(ui, t.scan, "Search the network once more", "The Pro device of the house looks, and the list of devices is complete after that. You can leave it out.", &mut |ui| if controls::button(ui, Icon::Search, "Look...").clicked() { want = Some(step("scan")) });
        }
        if own { quiet(ui, "The location your device was in is one of your own, so it stays.") } else {
            // The house can land under the temporary customer. Then he is its customer now.
            let same = house.as_ref().is_some_and(|h| h.temporary);
            if !landed { row(ui, t.location, "The temporary location", if device_gone { "It is empty. It cannot be brought back." } else { "First your Pro device has to be out of it." }, &mut |ui| if controls::named(controls::button_with(ui, Icon::Delete, "Delete...", Tone::Normal, device_gone, "First your Pro device has to be out of it"), "Delete... the temporary location").clicked() { want = Some(step("location")) }); }
            if same && let Some(h) = &house {
                let renamed = renamed(h);
                let real = &mut self.real;
                row(ui, renamed, &if renamed { format!("The customer is called \"{}\"", h.customer.name) } else { "The name of the customer".to_string() }, &format!("OvrC put the house under the temporary customer, so he stays, and is still called \"{}\". Give him his real name.", h.customer.name), &mut |ui| { ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    for (t, name) in real.iter_mut().zip(["First name", "Last name", "Phone", "Email"]) { entry(ui, name, t, if matches!(name, "Phone" | "Email") { "not needed" } else { "" }) }
                    let [first, last, phone, email] = [0, 1, 2, 3].map(|i| real[i].trim().to_string());
                    let bad = !email.is_empty() && !crate::ovrc::newjob_form::is_mail(&email);
                    if controls::button_with(ui, Icon::Edit, "Save his name...", Tone::Normal, !first.is_empty() && !last.is_empty() && !bad, if bad { "The email is not an email address" } else { "Type his first and last name" }).clicked() {
                        let mut a = json!({ "customer": h.customer.id, "first": first, "last": last, "display": format!("{first} {last}") });
                        for (k, v) in [("phone", phone), ("email", email)] { if !v.is_empty() { a[k] = json!(v) } }
                        want = Some(Doing::new("customer_change", a))
                    }
                }); });
            }
            else { row(ui, t.customer, "The temporary customer", if t.location { "He has no location any more. It cannot be brought back." } else { "First his location has to be gone." }, &mut |ui| if controls::named(controls::button_with(ui, Icon::Delete, "Delete...", Tone::Normal, t.location, "First his location has to be gone"), "Delete... the temporary customer").clicked() { want = Some(step("customer")) }); }
        }
        if let Some(h) = &house {
            ui.horizontal_wrapped(|ui| {
                quiet(ui, &format!("The location is called \"{}\" on your list.", some(&h.name, "nothing")));
                if controls::link(ui, "Change its name and address...").clicked() { self.out.settings = Some(h.id.clone()) }
            });
        }
        if let Some(d) = want { self.want(cx, d) }
        let owner = self.then_owner && house.is_some();
        let named = house.as_ref().is_some_and(|h| h.temporary);
        let all = device_gone && (own || landed || t.location && (t.customer || named));
        if house.is_some() && !owner { quiet(ui, "Did the house get a new owner, too? Then start again with \"Take over a system\" and say that it is on your list.") }
        let still = house.as_ref().filter(|h| h.temporary && !renamed(h)).map(|h| h.customer.name.clone());
        let l = house.map(|h| h.id).unwrap_or_default();
        *a = act(if owner { "Next: the new owner" } else { "Done" }, move |t, cx| {
            if owner { t.forget = t.job.clone(); t.owner.begin(cx, &l, true); return t.look_at(OWNER, Overview) }
            // He would stand on the list like this from now on.
            if let Some(n) = still { return t.leave = Some(kit::Ask::new("Leave the name like this?", format!("The customer is still called \"{n}\" on your list. You can give him his real name later as well, under Location Settings."), "Leave it like this", ())) }
            t.finish_site()
        }).map(|a| a.only(all, "First put away what stands above"));
    }
    /// Everything is put away: the engine may forget the job, and the house is shown.
    pub(super) fn finish_site(&mut self) {
        self.forget = self.job.clone();
        self.out.place = self.state().and_then(|s| s.house.as_ref()).map(|h| h.id.clone()).filter(|l| !l.is_empty());
        self.close();
    }
    /// "Give it up": from every step on which nothing is on its way.
    pub(super) fn can_give_up(&self) -> bool {
        self.job.is_some() && self.road == SITE && self.page != Some(Tidy) && self.state().is_some_and(|s| s.house.is_none() && !matches!(s.step.as_str(), "searching" | "finishing" | "running" | "place"))
    }
}

fn where_seen(at: &OnlineAt) -> String {
    let more = match (at.public.as_str(), at.lan.as_str()) { ("", "") => return "Your Pro device is online. OvrC does not say in which house.".into(), (p, "") => format!("the internet address {p}"), ("", l) => format!("the address {l} in its network"), (p, l) => format!("the internet address {p}, and {l} in its network") };
    format!("Your Pro device is online. OvrC sees it at {more}. Is that the customer's?")
}
/// The customer who was only made for the takeover has a name of his own now.
fn renamed(h: &House) -> bool { !h.customer.name.is_empty() && !h.customer.name.starts_with(TEMPORARY) }
/// "14 of 20 devices found (70%)".
fn share(f: &Found) -> String { if f.of > 0 { format!("{} of {} devices found ({}%)", f.found, f.of, (f.found as f64 / f.of as f64 * 100.0).round()) } else { format!("{} found", count(f.found, "device", "devices")) } }
fn bar(ui: &mut Ui, part: f32) {
    let c = colors();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    ui.painter().rect_filled(r, 4, c.line_strong);
    ui.painter().rect_filled(r.with_max_x(r.left() + r.width() * part.clamp(0.02, 1.0)), 4, c.accent);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_state_of_the_engine_has_its_page() {
        let at = |step: &str| page_of(&State { step: step.into(), ..Default::default() }, true);
        for (steps, p) in [(&["place"][..], Place), (&["device"], Device), (&["plug_in", "update", "scanning", "running"], Plug), (&["ready", "searching", "unclear", "nothing"], Search), (&["found", "finishing"], Take), (&["finished"], Left), (&["over"], Tidy)] { for s in steps { assert_eq!(at(s), p, "{s}") } }
        // Who began to tidy up goes on there.
        assert_eq!(page_of(&State { step: "finished".into(), tidy: Tidied { device: true, ..Default::default() }, ..Default::default() }, true), Tidy);
        assert_eq!(page_of(&State { step: "ready".into(), ..Default::default() }, false), Plug, "online says nothing about where it is");
    }
    #[test]
    fn what_was_found_in_words() {
        let f = |found, of| share(&Found { found, of, ..Default::default() });
        assert_eq!((f(14, 20), f(3, 0)), ("14 of 20 devices found (70%)".into(), "3 devices found".into()));
    }
}
