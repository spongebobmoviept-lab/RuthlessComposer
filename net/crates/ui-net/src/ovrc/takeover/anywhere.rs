//! From anywhere: the customer chooses his dealer himself at Control4, and then stands here until he is accepted or gets a no.
//! And what Control4 still wants, for one location or for all accounts.
use super::*;

/// His company as OvrC writes it: the customer has to type exactly that.
const COMPANY: &str = "net.ovrc_company";

/// Into which customer he goes.
#[derive(Default)]
pub struct Who { who: Chose, into_one: bool, first: String, last: String, display: String, notify: bool, find: String, customer: Option<String> }
impl Who {
    pub fn new(c: &Chose) -> Who { Who { who: c.clone(), first: c.first.clone(), last: c.last.clone(), display: some(&c.name, &format!("{} {}", c.first, c.last)).trim().into(), ..Default::default() } }
}

/// What the customer gets to read. The program sends it to nobody.
pub fn steps_for_him(company: &str) -> String {
    format!("How to choose us as your Control4 dealer:\n1. Go to customer.control4.com and sign in with your Control4 email and password.\n2. Open My Account, then Smart Home Pro.\n3. Press Change My Pro.\n4. Type this name exactly as it stands here: {company}\n5. Confirm it.\nIn the Control4 app it is under Settings, Support, your pro, Change Your Pro.\nYou get an email about it. Then tell us, so that we can accept you.")
}

impl Takeover {
    pub(super) fn tell_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        head(ui, "Send the customer these steps");
        para(ui, "He does this himself. The program sends nothing: copy it into a mail or a message.");
        let kept = cx.settings.get(COMPANY).and_then(Value::as_str).unwrap_or("").to_string();
        let ovrc = self.ready.now.as_ref().map(|r| r.company_name.trim().to_string()).unwrap_or_default();
        let mut name = self.company.take().unwrap_or(kept.clone());
        // OvrC says itself how it writes it. What a person typed before stays until he takes OvrC's.
        if !ovrc.is_empty() && !std::mem::replace(&mut self.company_read, true) && name.trim().is_empty() { name = ovrc.clone() }
        entry(ui, "Your company in OvrC", &mut name, "");
        if !ovrc.is_empty() && name.trim() == ovrc { quiet(ui, "This is how OvrC writes it. One letter wrong, and he does not find you.") }
        else if !ovrc.is_empty() {
            states::note(ui, Icon::Warning, &format!("OvrC writes it another way: {ovrc}"));
            if controls::button(ui, Icon::None, "Use OvrC's").clicked() { name = ovrc.clone() }
        } else if self.ready.busy() { ui.horizontal(|ui| { states::busy(ui); controls::hint(ui, "Asking OvrC how it writes the name..."); }); }
        else { quiet(ui, "Write it exactly as OvrC does. On OvrC's page it stands under your name at the top right, Company. One letter wrong, and he does not find you.") }
        if name.trim() != kept { cx.settings.set(COMPANY, name.trim()) }
        let text = steps_for_him(some(name.trim(), "(your company's name)"));
        ui.add_space(4.0);
        egui::Frame::new().fill(colors().pane).stroke(Stroke::new(1.0, colors().line)).corner_radius(6).inner_margin(10).show(ui, |ui| { ui.set_min_width(ui.available_width()); ui.add(egui::Label::new(&text).wrap().selectable(true)) });
        let there = !name.trim().is_empty();
        if controls::button_with(ui, Icon::Copy, "Copy the steps", Tone::Primary, there, "Type the name of your company first").clicked() { cx.ctx.copy_text(text); cx.ok("Copied. Send it to the customer") }
        states::note(ui, Icon::Info, "From the moment he does it until you accept him, his account belongs to no dealer. So look here soon after. If it does not work for him, the old dealer never gave him his account: then do it at the house.");
        self.company = Some(name);
        *a = act("Next: who chose you", |t, _| t.next()).map(|a| a.tone(Tone::Normal));
    }

    pub(super) fn wait_page(&mut self, ui: &mut Ui, cx: &mut Cx) {
        head(ui, "Who chose you");
        let Some(w) = self.waiting.now.clone() else { if waits(ui, &self.waiting, "Asking OvrC...") { self.waiting.again() } return };
        if w.waiting.is_empty() {
            states::note(ui, Icon::Info, "Nobody yet. It looks again every minute while this window is open. In the tab OvrC he shows up above your customers.");
            para(ui, "Did he do it already? Then the name of your company was probably not typed exactly. He gets an email when it worked.");
        }
        for c in &w.waiting {
            controls::card(ui, "", |ui| {
                self.one_waiting(ui, c);
                ui.horizontal(|ui| {
                    if controls::named(controls::primary(ui, Icon::None, "Accept..."), &format!("Accept... {}", c.name)).clicked() { (self.who, self.came, self.error) = (Who::new(c), None, None); self.page = Some(Page::Who) }
                    if controls::named(controls::button(ui, Icon::None, "Decline..."), &format!("Decline... {}", c.name)).clicked() { self.deny(cx, c) }
                });
            });
        }
        if w.more { quiet(ui, "There may be more of them than are shown here.") }
        if let Some(e) = &self.waiting.error { states::note(ui, Icon::Warning, &oops(e)) }
        if controls::button_with(ui, Icon::Refresh, "Look again", Tone::Normal, !self.waiting.busy(), "It is looking").clicked() { self.waiting.again() }
    }
    fn one_waiting(&self, ui: &mut Ui, c: &Chose) {
        ui.add(egui::Label::new(RichText::new(some(&c.name, "Customer without a name")).font(body_medium()).color(colors().strong)).wrap());
        let more = [&c.location, &c.phone, &c.email].into_iter().filter(|t| !t.is_empty()).cloned().collect::<Vec<_>>().join(", ");
        if !more.is_empty() { quiet(ui, &more) }
    }

    pub(super) fn who_page(&mut self, ui: &mut Ui, customers: Option<&Customers>, a: &mut Option<Act>) {
        let c = self.who.who.clone();
        if c.who.is_empty() { states::note(ui, Icon::Info, "Choose who it is first."); return *a = act("Who chose you", |t, _| t.go(Wait)) }
        head(ui, &format!("Accept {}", some(&c.name, "this customer")));
        self.one_waiting(ui, &c);
        para(ui, &format!("You become the dealer for {}. Where does he go on your list?", some(&c.location, "his house")));
        quiet(ui, "He and his old dealer got an email when he chose you. The program does not know whether another one goes out when you accept him.");
        controls::segments(ui, &mut self.who.into_one, &[(false, "A new customer"), (true, "One I have already")]);
        ui.add_space(4.0);
        let w = &mut self.who;
        if !w.into_one {
            entry(ui, "First name", &mut w.first, "");
            entry(ui, "Last name", &mut w.last, "");
            entry(ui, "Shown as", &mut w.display, "");
            controls::switch(ui, &mut w.notify, "Send me OvrC's notifications for him");
            let ok = !w.first.trim().is_empty() && !w.last.trim().is_empty();
            let args = json!({ "who": c.who, "first": w.first.trim(), "last": w.last.trim(), "display": w.display.trim(), "notify": w.notify });
            *a = act("Accept...", move |t, cx| t.want(cx, Doing::new("pending_accept", args))).map(|a| a.only(ok, "He needs a first and a last name"));
            return;
        }
        let Some(all) = customers else { return states::note(ui, Icon::Info, "Your customers are still being read.") };
        let wide = ui.available_width();
        crate::room::search(ui, &mut w.find, "Search by name", wide);
        let words: Vec<String> = w.find.to_lowercase().split_whitespace().map(str::to_string).collect();
        let mut list: Vec<_> = all.customers.iter().filter(|x| { let n = x.name.to_lowercase(); words.iter().all(|w| n.contains(w)) }).collect();
        list.sort_by(|a, b| kit::table::natural(&a.name, &b.name));
        if list.is_empty() { controls::hint(ui, "No customer of yours has these words."); }
        egui::ScrollArea::vertical().id_salt("takeover customers").max_height(scaled(170.0)).auto_shrink([false, true]).show(ui, |ui| for x in &list {
            let where_ = x.locations.iter().map(|l| if l.address.is_empty() { l.name.as_str() } else { l.address.as_str() }).collect::<Vec<_>>().join("; ");
            if card(ui, Icon::Users, some(&x.name, "Customer without a name"), &where_, w.customer.as_ref() == Some(&x.id), true) { w.customer = Some(x.id.clone()) }
        });
        let (ok, args) = (w.customer.is_some(), json!({ "who": c.who, "customer": w.customer }));
        *a = act("Accept...", move |t, cx| t.want(cx, Doing::new("pending_accept", args))).map(|a| a.only(ok, "Choose the customer first"));
    }

    pub(super) fn accepted_page(&mut self, ui: &mut Ui, cx: &mut Cx, a: &mut Option<Act>) {
        let Some(t) = self.accepted.clone() else { return *a = act("Who chose you", |t, _| t.go(Wait)) };
        if t.done == Some(true) {
            head(ui, &format!("You are the dealer of {}", some(&t.customer.name, "this customer")));
            controls::heading(ui, "What Control4 still wants");
            if t.location.id.is_empty() { quiet(ui, "OvrC does not show his location yet. Look at him on your list in some minutes.") } else { self.needs_of(ui, cx, &t.location.id) }
            controls::heading(ui, "What did not come over");
            points(ui, Icon::Notification, &["Notifications: choose whether OvrC tells you when something goes down there."]);
            if !t.location.id.is_empty() && controls::link(ui, "Choose it now...").clicked() { self.out.settings = Some(t.location.id.clone()) }
            points(ui, Icon::Hub, &["Are there OvrC devices of the old dealer in the house that are not on your list? Then take them over at the house, with a Pro device of yours."]);
        } else { head(ui, "It is not sure yet that you have him") }
        let l = t.location.id.clone();
        if t.done == Some(true) && !l.is_empty() { *a = act("Show his location", move |t, _| { t.out.place = Some(l); t.close() }) } else { *a = act("Who chose you", |t, _| { t.waiting.again(); t.go(Wait) }) }
    }

    // ------------------------------------------------------------ in the list of customers

    /// Those who wait stand above the customers, under a heading of their own.
    pub fn waiting_list(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(w) = self.waiting.now.clone().filter(|w| self.there() && !w.waiting.is_empty()) else { return };
        let mut accept = None;
        controls::padded(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            controls::heading(ui, &format!("Chose you as dealer ({}{})", w.waiting.len(), if w.more { "+" } else { "" }));
            egui::ScrollArea::vertical().id_salt("chose you").max_height(scaled(190.0)).auto_shrink([false, true]).show(ui, |ui| for c in &w.waiting {
                self.one_waiting(ui, c);
                ui.horizontal_wrapped(|ui| {
                    if controls::named(controls::button(ui, Icon::None, "Accept..."), &format!("Accept... {}", c.name)).clicked() { accept = Some(c.clone()) }
                    if controls::named(controls::button_with(ui, Icon::None, "Decline...", Tone::Quiet, true, ""), &format!("Decline... {}", c.name)).on_hover_text("He gets a mail that he has to choose another dealer. It asks first.").clicked() { self.deny(cx, c) }
                });
                ui.add_space(3.0);
            });
        });
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(r.x_range(), r.top() - ui.spacing().item_spacing.y / 2.0, Stroke::new(1.0, colors().line));
        if let Some(c) = accept { self.accept(&c) }
    }

    // ------------------------------------------------------------ what Control4 wants

    /// Of one location, with a button for what OvrC puts right by itself.
    pub(super) fn needs_of(&mut self, ui: &mut Ui, cx: &mut Cx, location: &str) {
        let k = self.needs.entry(location.into()).or_default();
        let Some(n) = k.now.clone() else { if waits(ui, k, "Asking what Control4 still wants...") { k.again() } return };
        if n.needs.is_empty() { states::note(ui, Icon::Ok, some(&n.says, "Control4 wants nothing more for this location.")) }
        for x in &n.needs { self.one_need(ui, cx, x, json!({ "location": location })) }
        if !n.tied_says.is_empty() { if n.tied_ok == Some(false) { states::note(ui, Icon::Warning, &n.tied_says) } else { quiet(ui, &n.tied_says) } }
    }
    fn one_need(&mut self, ui: &mut Ui, cx: &mut Cx, n: &Need, at: Value) {
        states::note(ui, Icon::Warning, &if n.ovrc_says.is_empty() { n.says.clone() } else { format!("{} OvrC says: \"{}\"", n.says, n.ovrc_says) });
        if n.fixable() {
            if controls::button(ui, Icon::None, "Put it right...").clicked() { let mut a = at; a["type"] = json!(n.kind); self.want(cx, Doing::new("account_resolve", a)) }
        } else if n.takeover() && controls::button(ui, Icon::None, "Take it over...").clicked() { self.start_known(n.kind.contains("DEALER_OF_RECORD")) }
        else if n.op == "register_check" { quiet(ui, "Open the location, then Control, and press \"Register this controller...\".") }
    }
    pub(super) fn needs_page(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if !self.needs_at.is_empty() { let l = self.needs_at.clone(); return self.needs_of(ui, cx, &l) }
        let Some(all) = self.every.now.clone() else { if waits(ui, &self.every, "Reading all your Control4 accounts. This can take a while...") { self.every.again() } return };
        para(ui, &all.says);
        for w in &all.needs {
            controls::card(ui, "", |ui| {
                ui.push_id(&w.account, |ui| {
                    ui.add(egui::Label::new(RichText::new(title(some(&w.name, "Account without a name"), &w.location.name)).font(body_medium()).color(colors().strong)).wrap());
                    // Two of the four only go by the location, so that is what is asked for when there is one.
                    let at = if w.location.id.is_empty() { json!({ "account": w.account }) } else { json!({ "location": w.location.id }) };
                    self.one_need(ui, cx, &w.need, at);
                });
            });
        }
    }
    /// On the page of a location: only when Control4 wants something for it.
    pub fn banner(&mut self, ui: &mut Ui, cx: &mut Cx, location: &str) {
        self.want_needs(cx, location);
        let all: Vec<Need> = self.needs.get(location).and_then(|k| k.now.as_ref()).map_or(vec![], |n| n.needs.clone());
        for n in all.iter().filter(|n| n.takeover() || n.fixable()) {
            crate::room::line(ui, Some((Icon::Warning, colors().warn)), &if n.takeover() { "Control4 says this system belongs to another dealer.".to_string() } else { format!("Something is to do at Control4 for this location: {}", n.says) });
            controls::toolbar(ui, |ui| {
                if n.takeover() { if controls::primary(ui, Icon::None, "Take it over...").clicked() { self.start_known(n.kind.contains("DEALER_OF_RECORD")) } }
                else if controls::button_with(ui, Icon::None, "Put it right...", Tone::Normal, !self.busy(), "One moment...").clicked() { self.put_right(cx, location, n) }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_customer_reads_the_name_of_the_company() {
        let t = steps_for_him("Example Sound & Light");
        assert!(t.contains("exactly as it stands here: Example Sound & Light\n") && t.contains("customer.control4.com"));
    }
}
