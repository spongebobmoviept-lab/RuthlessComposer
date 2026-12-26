//! What a new customer and a new location need, and the fields for it.
use super::fits::{Fits, Open, data, first_last, owner};
use super::newjob_ask::Named;
use super::shapes::Customers;
use area::{Cx, Jobs, Value, json};
use serde::Deserialize;
use egui::{RichText, Ui, vec2};
use kit::theme::small;
use kit::{Icon, colors, controls, states};

/// The name, the two letters, and its time zones: the usual words, and the name every computer knows it by.
struct Country { name: &'static str, code: &'static str, zones: &'static [(&'static str, &'static str)] }
const COUNTRIES: &[Country] = &[
    Country { name: "United States", code: "US", zones: &[("Eastern", "America/New_York"), ("Central", "America/Chicago"), ("Mountain", "America/Denver"), ("Arizona", "America/Phoenix"), ("Pacific", "America/Los_Angeles"), ("Alaska", "America/Anchorage"), ("Hawaii", "Pacific/Honolulu"), ("Puerto Rico", "America/Puerto_Rico")] },
    Country { name: "Canada", code: "CA", zones: &[("Eastern", "America/Toronto"), ("Central", "America/Winnipeg"), ("Saskatchewan", "America/Regina"), ("Mountain", "America/Edmonton"), ("Pacific", "America/Vancouver"), ("Atlantic", "America/Halifax"), ("Newfoundland", "America/St_Johns")] },
    Country { name: "Mexico", code: "MX", zones: &[("Mexico City", "America/Mexico_City"), ("Cancun", "America/Cancun"), ("Hermosillo", "America/Hermosillo"), ("Mazatlan", "America/Mazatlan"), ("Tijuana", "America/Tijuana")] },
    Country { name: "Australia", code: "AU", zones: &[("Sydney", "Australia/Sydney"), ("Brisbane", "Australia/Brisbane"), ("Adelaide", "Australia/Adelaide"), ("Darwin", "Australia/Darwin"), ("Perth", "Australia/Perth"), ("Hobart", "Australia/Hobart")] },
    Country { name: "Austria", code: "AT", zones: &[("Vienna", "Europe/Vienna")] },
    Country { name: "Belgium", code: "BE", zones: &[("Brussels", "Europe/Brussels")] },
    Country { name: "Denmark", code: "DK", zones: &[("Copenhagen", "Europe/Copenhagen")] },
    Country { name: "France", code: "FR", zones: &[("Paris", "Europe/Paris")] },
    Country { name: "Germany", code: "DE", zones: &[("Berlin", "Europe/Berlin")] },
    Country { name: "India", code: "IN", zones: &[("India", "Asia/Kolkata")] },
    Country { name: "Ireland", code: "IE", zones: &[("Dublin", "Europe/Dublin")] },
    Country { name: "Italy", code: "IT", zones: &[("Rome", "Europe/Rome")] },
    Country { name: "Netherlands", code: "NL", zones: &[("Amsterdam", "Europe/Amsterdam")] },
    Country { name: "New Zealand", code: "NZ", zones: &[("Auckland", "Pacific/Auckland")] },
    Country { name: "Norway", code: "NO", zones: &[("Oslo", "Europe/Oslo")] },
    Country { name: "Poland", code: "PL", zones: &[("Warsaw", "Europe/Warsaw")] },
    Country { name: "Singapore", code: "SG", zones: &[("Singapore", "Asia/Singapore")] },
    Country { name: "South Africa", code: "ZA", zones: &[("Johannesburg", "Africa/Johannesburg")] },
    Country { name: "Spain", code: "ES", zones: &[("Madrid", "Europe/Madrid"), ("Canary Islands", "Atlantic/Canary")] },
    Country { name: "Sweden", code: "SE", zones: &[("Stockholm", "Europe/Stockholm")] },
    Country { name: "Switzerland", code: "CH", zones: &[("Zurich", "Europe/Zurich")] },
    Country { name: "United Arab Emirates", code: "AE", zones: &[("Dubai", "Asia/Dubai")] },
    Country { name: "United Kingdom", code: "GB", zones: &[("London", "Europe/London")] },
];
const MAP: &str = "The place on the map is two numbers with a comma, like 41.88, -87.63.";
/// "41.88, -87.63", as a map copies it.
pub fn spot(t: &str) -> Option<(f64, f64)> {
    let (a, b) = t.trim().trim_matches(['(', ')']).split_once(',')?;
    let (a, b): (f64, f64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a.abs() <= 90.0 && b.abs() <= 180.0 && (a, b) != (0.0, 0.0)).then_some((a, b))
}
fn mail(t: &str) -> bool { let t = t.trim(); !t.contains(char::is_whitespace) && t.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.contains('@') && b.contains('.') && !b.starts_with('.') && !b.ends_with('.')) }
pub fn is_mail(t: &str) -> bool { mail(t) }

/// What OvrC has about a location, and what registering a controller there still needs.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Where { pub place: Spot, pub missing: Vec<String> }
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct Spot { pub(super) name: String, /** An office and no home. */ pub(super) commercial: Option<bool>, /** Does OvrC tell you when something goes down there? Nothing: it does not say. */ pub(super) notify: Option<bool>, address1: String, address2: String, pub(super) city: String, state: String, pub(super) postal: String, country: String, country_code: String, pub(super) timezone: String, lat: Option<f64>, lng: Option<f64> }
impl Where {
    /// "the city, the place on the map". Empty: the address is whole.
    pub fn lacks(&self) -> String { self.missing.iter().map(|m| match m.as_str() { "address1" => "the street", "city" => "the city", "postal" => "the postal code", "country" => "the country", "map" => "the place on the map", x => x }).collect::<Vec<_>>().join(", ") }
    pub fn line(&self) -> String { let p = &self.place; [&p.address1, &p.address2, &p.city, &p.state, &p.postal, &p.country].into_iter().filter(|t| !t.trim().is_empty()).cloned().collect::<Vec<_>>().join(", ") }
    pub fn map(&self) -> String { match (self.place.lat, self.place.lng) { (Some(a), Some(b)) => format!("{a}, {b}"), _ => String::new() } }
    /// "Central", or the name the computers have for it.
    pub fn zone(&self) -> String { if self.place.timezone.is_empty() { String::new() } else { zone_name(&self.place.country_code, &self.place.timezone) } }
    /// Country and time zone are asked for only when OvrC has none.
    pub fn bare(&self) -> bool { self.place.country.is_empty() || self.place.country_code.is_empty() || self.place.timezone.is_empty() }
}

pub struct Form {
    /// A location for a customer who is there already.
    pub of: Option<Named>,
    pub old: bool,
    find: String,
    first: String, last: String, company: String, phone: String, pub email: String,
    pub name: String, address: String, more: String, city: String, state: String, postal: String,
    country: String,
    /// A country that is not in the list of this window: its letters and its name, as OvrC has them.
    land_of: Option<(String, String)>,
    zone: String,
    /// A person picked the time zone, or it was there: the address does not change it any more, it only says when it does not fit.
    zoned: bool,
    fits: Fits,
    /// The time zones are on screen.
    choosing: bool,
    /// The place on the map was put in from the middle of a town.
    rough: String,
    pub office: bool,
    /// OvrC tells you when something goes down there.
    notify: bool,
    at: String,
    /// Country and time zone can be changed, too.
    pub land: bool,
    /// "Create" was pressed with something missing: from then on it says what.
    pub tried: bool,
    /// Bring that into view once.
    pub point: bool,
    map: Map,
}
/// "Find it on the map": the engine knows the link for an address, and reads the place out of a link that was pasted.
#[derive(Default)]
struct Map { jobs: Jobs<MapTodo>, /** The button was pressed. */ wanted: bool, /** This link was asked about. */ read: String, says: String }
enum MapTodo { Open, Read(String) }
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Spotted { link: String, lat: Option<f64>, lng: Option<f64>, says: String }
impl Default for Form {
    fn default() -> Self {
        let t = String::new;
        Form { of: None, old: false, find: t(), first: t(), last: t(), company: t(), phone: t(), email: t(), name: "Home".into(), address: t(), more: t(), city: t(), state: t(), postal: t(), country: "US".into(), land_of: None, zone: "America/New_York".into(), zoned: false, fits: Fits::default(), choosing: false, rough: t(), office: false, notify: false, land: false, at: t(), tried: false, point: false, map: Map::default() }
    }
}
impl Form {
    pub fn called(name: String) -> Form { Form { name, ..Form::default() } }
    /// Call it in every frame: what the map has to say.
    pub fn work(&mut self, cx: &mut Cx) {
        self.fit(cx);
        for (todo, r) in self.map.jobs.done() {
            match (todo, r.and_then(super::shapes::read::<Spotted>)) {
                (MapTodo::Open, Ok(m)) => if m.link.starts_with("https://") { cx.ctx.open_url(egui::OpenUrl::new_tab(m.link)) } else { self.map.says = m.says },
                (MapTodo::Read(t), Ok(m)) => if self.at == t { match (m.lat, m.lng) { (Some(a), Some(b)) => { self.at = format!("{a}, {b}"); self.map.says.clear() } _ => self.map.says = m.says } },
                (_, Err(e)) => self.map.says = e.message,
            }
        }
        if std::mem::take(&mut self.map.wanted) && !self.map.jobs.any() {
            let t = |s: &str| s.trim().to_string();
            self.map.jobs.start(MapTodo::Open, cx.run("ovrc", "map_find", json!({ "address1": t(&self.address), "city": t(&self.city), "state": t(&self.state), "postal": t(&self.postal), "country": self.country().1 })));
        }
        // A whole link out of the browser is as good as the two numbers.
        if self.at.trim().starts_with("http") && self.map.read != self.at { self.map.read = self.at.clone(); self.map.jobs.start(MapTodo::Read(self.at.clone()), cx.run("ovrc", "map_find", json!({ "pasted": self.at.trim() }))) }
    }
    /// The time zone and the middle of the town, out of what stands in the form.
    pub fn fit(&mut self, cx: &Cx) {
        if std::mem::take(&mut self.choosing) { self.fits.want_zones(cx) }
        if !self.fits.look(cx, &self.country, &self.city, &self.state, &self.postal, spot(&self.at)) || self.zoned { return }
        if let Some(z) = self.fits.now.as_ref().and_then(|f| f.timezone.clone()) { self.zone = z }
    }
    /// The time zone of the address, when it is another one than the form has, or OvrC.
    fn better(&self, has: &str) -> Option<String> { self.fits.now.as_ref().filter(|f| f.sure).and_then(|f| f.timezone.clone()).filter(|z| z != has && !same_time(z, has)) }
    /// Somebody typed something that would be lost.
    pub fn begun(&self) -> bool { self.of.is_some() || [&self.first, &self.last, &self.company, &self.phone, &self.email, &self.address, &self.city, &self.postal, &self.at].iter().any(|t| !t.trim().is_empty()) }
    pub fn customer(&self) -> String { match &self.of { Some(c) if self.old => c.name.clone(), _ => format!("{} {}", self.first.trim(), self.last.trim()).trim().to_string() } }
    /// What is missing, in the order of the fields. Empty: it can go.
    pub fn missing(&self, all: Option<&Customers>) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut need = |ok: bool, what: &str| if !ok { out.push(what.into()) };
        let is = |t: &str| !t.trim().is_empty();
        if self.old { need(self.of.is_some(), "Choose the customer.") }
        else {
            need(is(&self.first) && is(&self.last), "First name and last name are missing.");
            need(!is(&self.email) || mail(&self.email), "The email is not an email address.");
            if let Some(c) = self.twin(all) { need(false, &format!("You have a customer \"{c}\" already. Add a location to that one, or type the name another way.")) }
        }
        out.extend(self.missing_place());
        out
    }
    /// The same for the location alone.
    pub fn missing_place(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut need = |ok: bool, what: &str| if !ok { out.push(what.into()) };
        let is = |t: &str| !t.trim().is_empty();
        need(is(&self.name), "The location needs a name, like Home or Office.");
        need(is(&self.address), "The street and number are missing.");
        need(is(&self.city) && is(&self.postal), "City and postal code are missing.");
        need(!is(&self.at) || spot(&self.at).is_some(), MAP);
        out
    }
    fn twin(&self, all: Option<&Customers>) -> Option<String> { let n = self.customer(); all?.customers.iter().find(|c| !n.is_empty() && c.name.trim().eq_ignore_ascii_case(&n)).map(|c| c.name.clone()) }
    /// The op, and what goes into it.
    pub fn call(&self) -> (&'static str, Value) { self.call_with(self.of.as_ref().filter(|_| self.old)) }
    /// Only a location, for a customer who is there.
    pub fn call_for(&self, customer: &Named) -> (&'static str, Value) { self.call_with(Some(customer)) }
    fn call_with(&self, old: Option<&Named>) -> (&'static str, Value) {
        let c = self.country();
        let t = |s: &str| s.trim().to_string();
        let mut place = json!({ "name": t(&self.name), "address1": t(&self.address), "address2": t(&self.more), "city": t(&self.city), "state": t(&self.state), "postal": t(&self.postal), "country": c.1, "country_code": c.0, "timezone": self.zone, "commercial": self.office, "notify": self.notify });
        if let Some((a, b)) = spot(&self.at) { (place["lat"], place["lng"]) = (json!(a), json!(b)) }
        match old {
            Some(c) => ("location_new", json!({ "customer": c.id, "place": place })),
            _ => {
                let mut a = json!({ "first": t(&self.first), "last": t(&self.last), "business": t(&self.company), "phone": t(&self.phone), "place": place });
                // Left out and not empty: then nobody can be mailed.
                if !self.email.trim().is_empty() { a["email"] = json!(t(&self.email)) }
                ("customer_new", a)
            }
        }
    }
    /// The address of a location that is there.
    pub fn fill(&mut self, w: &Where) {
        let p = &w.place;
        (self.address, self.more, self.city, self.state, self.postal) = (p.address1.clone(), p.address2.clone(), p.city.clone(), p.state.clone(), p.postal.clone());
        self.at = w.map();
        // What this window has no name for stays as OvrC has it, too: it must never turn into another one by a Save.
        if !p.country_code.trim().is_empty() {
            self.country = p.country_code.trim().to_uppercase();
            self.land_of = Some((self.country.clone(), if p.country.is_empty() { self.country.clone() } else { p.country.clone() })).filter(|c| !COUNTRIES.iter().any(|x| x.code == c.0));
            if self.land_of.is_some() || p.timezone.is_empty() { self.zone = zones(&self.country).first().map_or(String::new(), |z| z.0.clone()) }
        }
        if !p.timezone.trim().is_empty() { (self.zone, self.zoned) = (p.timezone.trim().into(), true) }
    }
    /// Only the address of a location that is there, as [`Form::ui`]. True: read it out of the open project.
    pub fn address_ui(&mut self, ui: &mut Ui, w: &Where, project: &Open, reading: bool) -> bool {
        if self.tried && spot(&self.at).is_none() && !self.at.trim().is_empty() { states::note(ui, Icon::Warning, MAP) }
        let land = w.bare() || self.land;
        let read = self.place_ui(ui, project, reading, land);
        // Not shown, so nobody would see that the new address has another one.
        if !land && let Some(z) = self.better(&w.place.timezone) {
            states::note(ui, Icon::Warning, &format!("This address is in the time zone {}. OvrC has {}.", zone_name(&self.country, &z), w.zone()));
            if controls::button(ui, Icon::None, &format!("Use {}", zone_name(&self.country, &z))).clicked() { (self.zone, self.zoned, self.land) = (z, true, true) }
        }
        read
    }
    pub fn address_good(&self) -> bool { self.at.trim().is_empty() || spot(&self.at).is_some() }
    /// What changes about it. The rest of what OvrC has stays as it is.
    pub fn change(&self, location: &str, w: &Where) -> Value {
        let t = |s: &str| s.trim().to_string();
        let mut place = json!({ "address1": t(&self.address), "address2": t(&self.more), "city": t(&self.city), "state": t(&self.state), "postal": t(&self.postal) });
        if let Some((a, b)) = spot(&self.at) { (place["lat"], place["lng"]) = (json!(a), json!(b)) }
        if w.bare() || self.land { let c = self.country(); (place["country"], place["country_code"]) = (json!(c.1), json!(c.0)); if !self.zone.is_empty() { place["timezone"] = json!(self.zone) } }
        json!({ "location": location, "place": place })
    }
    /// Its two letters, and its name.
    fn country(&self) -> (String, String) { self.land_of.clone().filter(|c| c.0 == self.country).unwrap_or_else(|| { let c = COUNTRIES.iter().find(|c| c.code == self.country).unwrap_or(&COUNTRIES[0]); (c.code.into(), c.name.into()) }) }
    /// What the open project knows, for what is still empty: its address, and for a new customer its owner, too. False: there is nothing in it.
    pub fn from_project(&mut self, v: &Value, person: bool) -> bool {
        let get = |k: &str| data(v, k);
        let at = format!("{}, {}", get("latitude"), get("longitude"));
        let mut took = false;
        let mut put = |to: &mut String, t: String| if to.trim().is_empty() && !t.is_empty() { *to = t; took = true };
        put(&mut self.city, get("city_name"));
        put(&mut self.postal, get("zipcode"));
        if spot(&at).is_some() { put(&mut self.at, at) }
        // The street stands with the owner, on the first line of his address. Without a number in it, it is something else.
        if let Some(street) = owner(v, "address").lines().next().map(str::trim).filter(|l| l.contains(|c: char| c.is_ascii_digit()) && !l.contains(',')) { put(&mut self.address, street.into()) }
        if person && !self.old {
            if self.first.trim().is_empty() && self.last.trim().is_empty() {
                match first_last(&owner(v, "name")) { Some((a, b)) => { put(&mut self.first, a); put(&mut self.last, b) } None => put(&mut self.company, owner(v, "name")) }
            }
            put(&mut self.phone, owner(v, "phone"));
            if mail(&owner(v, "email")) { put(&mut self.email, owner(v, "email")) }
        }
        if !self.zoned {
            let code = get("country_code").to_uppercase();
            if let Some(c) = COUNTRIES.iter().find(|c| c.code == code) { if self.country != c.code { (self.country, self.zone) = (c.code.into(), c.zones[0].1.into()) } }
            // The project's own one, also when this window has no name for it.
            let zone = get("timezone");
            if zone.contains('/') { (self.zone, self.zoned) = (zone, true) }
        }
        took
    }

    /// The first: read the address out of the open project. The second: empty everything.
    pub fn ui(&mut self, ui: &mut Ui, all: Option<&Customers>, project: &Open, reading: bool) -> (bool, bool) {
        let c = colors();
        let (mut read, mut empty) = (false, false);
        let top = ui.horizontal(|ui| {
            controls::segments(ui, &mut self.old, &[(false, "New customer"), (true, "A customer you have")]);
            if self.begun() { empty = controls::link(ui, "Empty the form").clicked() }
        }).response;
        if self.tried {
            let missing = self.missing(all);
            for t in &missing { states::note(ui, Icon::Warning, t) }
            if std::mem::take(&mut self.point) && !missing.is_empty() { top.scroll_to_me(Some(egui::Align::Min)) }
        }
        ui.add_space(4.0);
        if self.old {
            match &self.of {
                Some(o) => { let name = o.name.clone(); let mut other = false; ui.horizontal(|ui| { Icon::Users.show(ui); ui.label(RichText::new(name).color(c.strong)); other = controls::link(ui, "Choose another").clicked() }); if other { self.of = None } }
                None => {
                    let w = ui.available_width();
                    crate::room::search(ui, &mut self.find, "Customer to add a location to", w);
                    let words: Vec<String> = self.find.to_lowercase().split_whitespace().map(str::to_string).collect();
                    let mut hits: Vec<_> = all.iter().flat_map(|a| &a.customers).filter(|x| { let n = x.name.to_lowercase(); words.iter().all(|w| n.contains(w)) }).collect();
                    hits.sort_by(|a, b| kit::table::natural(&a.name, &b.name));
                    egui::ScrollArea::vertical().id_salt("customers").max_height(crate::room::scaled(120.0)).auto_shrink([false, true]).show(ui, |ui| for x in &hits {
                        if ui.add(egui::RadioButton::new(false, &x.name)).clicked() { self.of = Some(Named { id: x.id.clone(), name: x.name.clone() }) }
                    });
                    if hits.is_empty() { controls::hint(ui, if all.is_some() { "No customer with these words." } else { "Reading the customers..." }); }
                }
            }
        } else {
            self.person_ui(ui)
        }
        read |= self.location_ui(ui, project, reading);
        (read, empty)
    }
    /// Who he is.
    pub fn person_ui(&mut self, ui: &mut Ui) {
        two(ui, |ui, w| { put(ui, w, "First name", &mut self.first, "", true); put(ui, w, "Last name", &mut self.last, "", false) });
        two(ui, |ui, w| { put(ui, w, "Company, if there is one", &mut self.company, "", false); put(ui, w, "Phone", &mut self.phone, "", false) });
        put(ui, 0.0, "Email", &mut self.email, "", false);
        hint(ui, "You can leave the email empty. It is not known yet whether OvrC mails a new customer. When the account is handed over, this address stands there already.");
    }
    /// What stands in the way of making him for a house that is taken over: less than for a new job, unless a controller has to be registered there.
    pub fn lacks_owner(&self, control4: bool) -> Option<String> {
        let e = |t: &str| t.trim().is_empty();
        if e(&self.first) || e(&self.last) { return Some("Type his first and last name".into()) }
        if e(&self.name) { return Some("Give the location a name".into()) }
        if !e(&self.email) && !mail(&self.email) { return Some("The email is not an email address".into()) }
        if !self.address_good() { return Some(MAP.trim_end_matches('.').into()) }
        if control4 && (e(&self.city) || e(&self.postal)) { return Some("Registering wants the city and the postal code".into()) }
        if control4 && e(&self.at) { return Some("Registering wants the place on the map".into()) }
        None
    }
    /// The same house for somebody else: the address is there already, and the customer is not.
    pub fn same_house(&mut self, w: &Where) {
        if !self.address.trim().is_empty() || !self.city.trim().is_empty() || !self.postal.trim().is_empty() { return }
        self.fill(w);
        self.office = w.place.commercial == Some(true);
    }
    /// A location to be made: its name, what it is, and its address. True: read it out of the open project.
    pub fn location_ui(&mut self, ui: &mut Ui, project: &Open, reading: bool) -> bool {
        controls::heading(ui, "The location");
        self.name_ui(ui);
        let read = self.place_ui(ui, project, reading, true);
        controls::switch(ui, &mut self.notify, "Tell me when something goes down here");
        read
    }
    /// First the usual ones of the country, then the one that is chosen, then every other one that OvrC knows.
    fn all_zones(&self) -> Vec<(String, String)> {
        let mut out = zones(&self.country);
        if !self.zone.is_empty() && !out.iter().any(|z| z.0 == self.zone) { out.insert(0, (self.zone.clone(), zone_name(&self.country, &self.zone))) }
        for z in &self.fits.zones { if !out.iter().any(|x| x.0 == z.id) { out.push((z.id.clone(), if z.name.is_empty() { z.id.clone() } else { format!("{} ({})", z.name, z.id) })) } }
        out
    }
    pub fn name_ui(&mut self, ui: &mut Ui) {
        two(ui, |ui, w| {
            put(ui, w, "Name of the location", &mut self.name, "", false);
            ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.y = 2.0; controls::hint(ui, "It is a"); controls::segments(ui, &mut self.office, &[(false, "Home"), (true, "Business")]) });
        });
    }
    /// "the city, the place on the map": what registering a controller there needs and the form does not have. The country always is there.
    pub fn lacks(&self) -> String { [("the street", &self.address), ("the city", &self.city), ("the postal code", &self.postal), ("the place on the map", &self.at)].into_iter().filter(|x| x.1.trim().is_empty()).map(|x| x.0).collect::<Vec<_>>().join(", ") }
    /// The fields of the address. True: read it out of the open project.
    fn place_ui(&mut self, ui: &mut Ui, project: &Open, reading: bool, land: bool) -> bool {
        let mut read = false;
        if project.on {
            ui.horizontal_wrapped(|ui| {
                let text = if project.name.is_empty() { TAKE.to_string() } else { format!("{TAKE}, \"{}\"", project.name) };
                read = controls::named(controls::button_with(ui, Icon::Project, &text, controls::Tone::Normal, !reading, "Reading the project..."), TAKE).on_hover_text("Its owner, city, postal code, time zone and place on the map, as the project on the controller has them. Only what is still empty is filled in.").clicked();
                if reading { states::busy(ui) }
            });
            if !project.other.is_empty() { states::note(ui, Icon::Warning, &format!("The open project belongs to another house: OvrC has it as {}. Take it only if that is where this one is, too.", project.other)) }
        }
        two(ui, |ui, w| { put(ui, w, "Street and number", &mut self.address, "", false); put(ui, w, "Apartment, floor (not needed)", &mut self.more, "", false) });
        let w = (ui.available_width() - 24.0) / 4.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            put(ui, w * 2.0, "City", &mut self.city, "", false);
            put(ui, w, "State", &mut self.state, "like IL", false);
            put(ui, w, "Postal code", &mut self.postal, "", false);
        });
        self.choosing = land;
        if land {
            two(ui, |ui, w| {
                let own = self.land_of.clone();
                let mut names: Vec<(String, &str)> = countries().collect();
                if let Some((k, n)) = &own { names.insert(0, (k.clone(), n)) }
                if pick(ui, w, "Country", &mut self.country, &names) { self.zoned = false; self.zone = zones(&self.country).first().map_or(String::new(), |z| z.0.clone()) }
                let all = self.all_zones();
                self.zoned |= pick(ui, w, "Time zone", &mut self.zone, &all.iter().map(|z| (z.0.clone(), z.1.as_str())).collect::<Vec<_>>());
            });
            let (country, has) = (self.country.clone(), self.zone.clone());
            if let Some(z) = self.better(&has) {
                states::note(ui, Icon::Warning, &format!("This address is in the time zone {}, and {} is chosen.", zone_name(&country, &z), zone_name(&country, &has)));
                if controls::button(ui, Icon::None, &format!("Use {}", zone_name(&country, &z))).clicked() { (self.zone, self.zoned) = (z, true) }
            } else if let Some(f) = self.fits.now.as_ref().filter(|f| !f.sure && f.timezone.is_some() && !self.zoned) { hint(ui, &f.says) }
        }
        put(ui, 0.0, "Place on the map", &mut self.at, "like 41.88, -87.63", false);
        ui.horizontal(|ui| {
            self.map.wanted |= controls::button_with(ui, Icon::Site, "Find it on the map", controls::Tone::Normal, !self.address.trim().is_empty() && !self.city.trim().is_empty() && !self.map.jobs.any(), "Type the street and the city first").on_hover_text("Opens Google Maps in your browser at this address").clicked();
            if self.map.jobs.any() { states::busy(ui) }
            if self.at.trim().is_empty() {
                if project.on && project.other.is_empty() { read |= controls::button_with(ui, Icon::Project, "The project's place", controls::Tone::Normal, !reading, "Reading the project...").on_hover_text("The place on the map that the open project has").clicked() }
                if let Some(f) = self.fits.now.as_ref().filter(|f| !f.exact && f.lat.is_some()) && let Some((a, b)) = f.lat.zip(f.lng) && controls::link(ui, "Use the middle of the town for now").on_hover_text(&f.says).clicked() { self.at = format!("{a}, {b}"); self.rough = self.at.clone() }
            }
        });
        if !self.rough.is_empty() && self.at == self.rough { states::note(ui, Icon::Info, "This is the middle of the postal code or the town, not the house. It is good enough for sunrise and the weather, and for registering. Put in the house itself when you know it.") }
        hint(ui, "In the map, right-click the house and click the two numbers on top: that copies them. Paste them here. The whole link of the map's page works, too.");
        if !self.map.says.is_empty() && spot(&self.at).is_none() { states::note(ui, Icon::Warning, &self.map.says) }
        // Said here, where it can be put right, and not only in the question.
        let lacks = self.lacks();
        // In an empty form everything is missing: that is no news.
        if !lacks.is_empty() && [&self.address, &self.city, &self.postal].iter().any(|t| !t.trim().is_empty()) { hint(ui, &format!("Still missing for registering a controller here: {lacks}.")) }
        read
    }
}
const TAKE: &str = "Take it from the open project";
/// The usual ones of a country, as people call them.
pub fn zones(code: &str) -> Vec<(String, String)> { COUNTRIES.iter().find(|c| c.code == code).map(|c| c.zones.iter().map(|(n, z)| (z.to_string(), n.to_string())).collect()).unwrap_or_default() }
/// Two letters and a name each.
pub fn countries() -> impl Iterator<Item = (String, &'static str)> { COUNTRIES.iter().map(|c| (c.code.to_string(), c.name)) }
/// The country whose usual time zone this is.
pub fn country_of(zone: &str) -> Option<&'static str> { COUNTRIES.iter().find(|c| c.zones.iter().any(|z| z.1 == zone)).map(|c| c.code) }
pub fn country_name(code: &str) -> Option<&'static str> { COUNTRIES.iter().find(|c| c.code.eq_ignore_ascii_case(code.trim())).map(|c| c.name) }
/// "Central", or for one without such a name "America/Boise".
pub fn zone_name(country: &str, zone: &str) -> String { zones(country).into_iter().chain(COUNTRIES.iter().flat_map(|c| zones(c.code))).find(|z| z.0 == zone).map_or(if zone.is_empty() { "not known".into() } else { zone.replace('_', " ") }, |z| z.1) }
/// Two names for the same hours all year, today: nobody has to be warned about Detroit and New York.
pub fn same_time(a: &str, b: &str) -> bool {
    const SAME: &[&[&str]] = &[
        &["America/New_York", "America/Detroit", "America/Indiana/Indianapolis", "America/Kentucky/Louisville", "America/Kentucky/Monticello", "America/Indiana/Vincennes", "America/Indiana/Winamac", "America/Indiana/Marengo", "America/Indiana/Petersburg", "America/Indiana/Vevay", "America/Toronto", "US/Eastern"],
        &["America/Chicago", "America/Menominee", "America/Indiana/Knox", "America/Indiana/Tell_City", "America/North_Dakota/Center", "America/North_Dakota/New_Salem", "America/North_Dakota/Beulah", "America/Winnipeg", "US/Central"],
        &["America/Denver", "America/Boise", "America/Edmonton", "US/Mountain"],
        &["America/Los_Angeles", "America/Vancouver", "America/Tijuana", "US/Pacific"],
        &["America/Anchorage", "America/Juneau", "America/Sitka", "America/Metlakatla", "America/Yakutat", "America/Nome"],
    ];
    a == b || SAME.iter().any(|g| g.contains(&a) && g.contains(&b))
}

fn hint(ui: &mut Ui, t: &str) { ui.add(egui::Label::new(RichText::new(t).font(small()).color(colors().muted)).wrap()); }
/// Two fields beside each other, both this wide.
pub fn two(ui: &mut Ui, add: impl FnOnce(&mut Ui, f32)) { let w = (ui.available_width() - 12.0) / 2.0; ui.horizontal_top(|ui| { ui.spacing_mut().item_spacing.x = 12.0; add(ui, w) }); }
/// A field with its name above it, and the example beside the name: inside the empty field it reads as if it were filled in. Width 0: all there is.
pub fn put(ui: &mut Ui, w: f32, name: &str, text: &mut String, example: &str, first: bool) {
    let w = if w <= 0.0 { ui.available_width() } else { w };
    ui.allocate_ui(vec2(w, 44.0), |ui| ui.vertical(|ui| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = 2.0;
        // A click on the name goes into the field, too.
        let label = ui.add(egui::Label::new(RichText::new(if example.is_empty() { name.to_string() } else { format!("{name}, {example}") }).font(small()).color(colors().muted)).truncate().selectable(false).sense(egui::Sense::click()));
        let r = controls::named(controls::field(ui, text, "", w), name);
        if label.clicked() { r.request_focus() }
        // Half of it may be under the edge of a small window.
        if r.gained_focus() { r.scroll_to_me(None) }
        if first { crate::room::first(r, text); }
    }));
}
fn pick<T: PartialEq + Clone>(ui: &mut Ui, w: f32, name: &str, v: &mut T, all: &[(T, &str)]) -> bool {
    ui.allocate_ui(vec2(w, 44.0), |ui| ui.vertical(|ui| { ui.set_width(w); ui.spacing_mut().item_spacing.y = 2.0; controls::hint(ui, name); controls::choice(ui, name, v, all, w) }).inner).inner
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_place_on_the_map() {
        assert_eq!(spot("41.88, -87.63"), Some((41.88, -87.63)));
        assert_eq!(spot("(41.88,-87.63)"), Some((41.88, -87.63)));
        for t in ["", "41.88", "north, west", "141.0, 5.0", "0, 0", "1, 2, 3"] { assert_eq!(spot(t), None, "{t}") }
    }
    #[test]
    fn the_countries_are_whole() { assert!(COUNTRIES.iter().all(|c| c.code.len() == 2 && !c.zones.is_empty() && c.zones.iter().all(|z| z.1.contains('/')))) }
    #[test]
    fn without_an_email_the_field_is_not_there() {
        let mut f = Form { first: "Cedar".into(), last: "Cabin".into(), address: "1 Trail".into(), city: "Exampleton".into(), postal: "00000".into(), ..Default::default() };
        assert!(f.missing(None).is_empty());
        assert!(f.call().1.get("email").is_none());
        f.email = "owner@".into();
        assert_eq!(f.missing(None), ["The email is not an email address."]);
        f.email = "owner@example.com".into();
        assert_eq!((f.call().0, f.call().1["email"].as_str()), ("customer_new", Some("owner@example.com")));
        f.at = "somewhere".into();
        assert_eq!(f.missing(None).len(), 1);
    }
    /// A time zone this program has no name for stays as OvrC has it.
    #[test]
    fn a_change_of_the_address_leaves_the_rest_alone() {
        let w: Where = serde_json::from_value(json!({ "place": { "address1": "1 Trail", "city": "Exampleton", "country": "United States", "country_code": "US", "timezone": "America/Boise" }, "missing": ["postal", "map"] })).unwrap();
        let mut f = Form::default();
        f.fill(&w);
        (f.postal, f.at) = ("00000".into(), "43.6, -116.2".into());
        assert_eq!(f.change("L", &w), json!({ "location": "L", "place": { "address1": "1 Trail", "address2": "", "city": "Exampleton", "state": "", "postal": "00000", "lat": 43.6, "lng": -116.2 } }));
        assert_eq!((w.lacks().as_str(), w.line().as_str()), ("the postal code, the place on the map", "1 Trail, Exampleton, United States"));
        // Opened with "Change...", it is still the one it was: Boise and not Eastern.
        f.land = true;
        assert_eq!((f.change("L", &w)["place"]["timezone"].as_str(), f.all_zones()[0].0.as_str()), (Some("America/Boise"), "America/Boise"));
        assert_eq!(Form::default().change("L", &Where::default())["place"]["timezone"], "America/New_York", "OvrC has none: the form's own first pick");
    }
    /// The country and the time zone of a house in a place this window has no name for.
    #[test]
    fn a_country_that_is_not_in_the_list_stays() {
        let w: Where = serde_json::from_value(json!({ "place": { "address1": "1 Rue", "country": "Luxembourg", "country_code": "LU", "timezone": "Europe/Luxembourg" } })).unwrap();
        let mut f = Form::default();
        f.fill(&w);
        f.land = true;
        let p = f.change("L", &w)["place"].clone();
        assert_eq!((&p["country"], &p["country_code"], &p["timezone"]), (&json!("Luxembourg"), &json!("LU"), &json!("Europe/Luxembourg")));
    }
    #[test]
    fn only_what_is_empty_comes_from_the_project() {
        let mut f = Form { city: "Sampleville".into(), ..Default::default() };
        assert!(f.from_project(&json!({ "data": { "city_name": "Exampleton", "zipcode": "00000", "latitude": "39.7", "longitude": "-105.0", "country_code": "US", "timezone": "America/Denver" } }), true));
        assert_eq!((f.city.as_str(), f.postal.as_str(), f.at.as_str(), f.zone.as_str()), ("Sampleville", "00000", "39.7, -105.0", "America/Denver"));
        assert!(!Form::default().from_project(&json!({ "data": { "latitude": 0, "longitude": 0 } }), true));
        // A time zone without a name here: it is the project's one all the same, and not the first of the country.
        for z in ["America/Boise", "America/Detroit"] {
            let mut f = Form::default();
            f.from_project(&json!({ "data": { "zipcode": "00000", "country_code": "US", "timezone": z } }), true);
            assert_eq!(f.call().1["place"]["timezone"], z);
        }
    }
    #[test]
    fn the_owner_of_the_project_becomes_the_customer() {
        let v = json!({ "data": {}, "information": { "owner": { "name": "Ann Sample", "address": "1 Example Way\nExampleton, IL 00000", "phone": "555-0100", "email": "ann@example.com" } } });
        let mut f = Form::default();
        assert!(f.from_project(&v, true));
        let a = f.call().1;
        assert_eq!((&a["first"], &a["last"], &a["phone"], &a["email"], &a["place"]["address1"]), (&json!("Ann"), &json!("Sample"), &json!("555-0100"), &json!("ann@example.com"), &json!("1 Example Way")));
        // For a location of somebody who is there, only the street.
        let mut f = Form::default();
        f.from_project(&v, false);
        assert_eq!((f.first.as_str(), f.address.as_str()), ("", "1 Example Way"));
    }
    #[test]
    fn what_a_new_owner_needs() {
        let mut f = Form { first: "Ann".into(), last: "Sample".into(), name: "Main House".into(), ..Default::default() };
        assert!(f.lacks_owner(true).unwrap().contains("city"));
        (f.city, f.postal) = ("Exampleton".into(), "00000".into());
        assert!(f.lacks_owner(true).unwrap().contains("map"));
        f.at = "41.881, -87.623".into();
        assert_eq!((f.lacks_owner(true), &f.call().1["place"]["lng"]), (None, &json!(-87.623)));
        f.at.clear();
        assert_eq!(f.lacks_owner(false), None);
    }
    #[test]
    fn the_same_hours_are_no_news() {
        assert!(same_time("America/Detroit", "America/New_York") && same_time("Asia/Tokyo", "Asia/Tokyo"));
        assert!(!same_time("America/Phoenix", "America/Denver") && !same_time("America/Chicago", "America/New_York"));
    }
}
