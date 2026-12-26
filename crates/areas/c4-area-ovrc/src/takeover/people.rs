//! What the customer can press himself, who may do what in your company, and the plan of a system.
//! `native/OVRC-FULL.md`, slice 11. Not tried on a real account. Nobody writes a mail here without a person.
use super::av::{bad, info, secret};
use super::control::label;
use super::step::Step;
use super::{first_time, is, layer, told, Todo as Any};
use crate::house::{name, number, rows, text};
use crate::wire::{Ext, Id, Rest, Secret};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};

/// What one of your people, or a customer in his app, reaches.
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    pub all: bool,
    pub locations: Vec<String>,
    pub cameras: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Invite { customer: Id, email: String, reach: Reach },
    InviteAgain { customer: Id, person: Ext },
    Person { customer: Id, person: Ext, reach: Reach },
    SignIn { customer: Id, person: Ext, name: Option<String>, on: Option<bool> },
    PersonGone { customer: Id, person: Ext },
    ButtonsOn { customer: Id, on: bool },
    Button { location: Id, button: Option<Ext>, body: Value },
    ButtonPlace { location: Id, button: Ext, place: i64 },
    ButtonGone { location: Id, button: Ext },
    ButtonRun { location: Id, button: Ext },
    PlanUp { location: Id, plan: Option<&'static str>, no_assist: bool },
    PlanAgain { location: Id },
    PlanFour { location: Id, plan: Option<&'static str> },
    HisData { customer: Id },
    Group { group: Option<Ext>, set: Value },
    GroupGone { group: Ext },
    Colleague { person: Ext, first: String, last: String },
    ColleagueAgain { person: Ext },
    ColleagueGone { person: Ext },
    Owner { person: Ext, groups: Vec<String> },
    Dealer { user: String, password: Option<Secret> },
}
impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Invite { .. } => "client_invite",
            Todo::InviteAgain { .. } => "client_invite_again",
            Todo::Person { .. } => "client_reach",
            Todo::SignIn { .. } => "client_change",
            Todo::PersonGone { .. } => "client_delete",
            Todo::ButtonsOn { .. } => "client_buttons",
            Todo::Button { button: None, .. } => "button_new",
            Todo::Button { .. } => "button_change",
            Todo::ButtonPlace { .. } => "button_place",
            Todo::ButtonGone { .. } => "button_delete",
            Todo::ButtonRun { .. } => "button_run",
            Todo::PlanUp { .. } => "plan_new",
            Todo::PlanAgain { .. } => "plan_mail_again",
            Todo::PlanFour { .. } => "plan_four",
            Todo::HisData { .. } => "customer_data",
            Todo::Group { group: None, .. } => "group_new",
            Todo::Group { .. } => "group_change",
            Todo::GroupGone { .. } => "group_delete",
            Todo::Colleague { .. } => "colleague_change",
            Todo::ColleagueAgain { .. } => "colleague_mail_again",
            Todo::ColleagueGone { .. } => "colleague_delete",
            Todo::Owner { .. } => "company_owner",
            Todo::Dealer { password: Some(_), .. } => "dealer_link",
            Todo::Dealer { .. } => "dealer_unlink",
        }
    }
    pub(super) fn whose(&self) -> (Option<Id>, Option<&Id>) {
        match self {
            Todo::Invite { customer, .. } | Todo::InviteAgain { customer, .. } | Todo::Person { customer, .. } | Todo::SignIn { customer, .. } | Todo::PersonGone { customer, .. } | Todo::ButtonsOn { customer, .. } | Todo::HisData { customer } => (None, Some(customer)),
            Todo::Button { location, .. } | Todo::ButtonPlace { location, .. } | Todo::ButtonGone { location, .. } | Todo::ButtonRun { location, .. } | Todo::PlanUp { location, .. } | Todo::PlanAgain { location } | Todo::PlanFour { location, .. } => (Some(location.clone()), None),
            // His own company.
            Todo::Group { .. } | Todo::GroupGone { .. } | Todo::Colleague { .. } | Todo::ColleagueAgain { .. } | Todo::ColleagueGone { .. } | Todo::Owner { .. } | Todo::Dealer { .. } => (None, None),
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        let (l, c) = self.whose();
        l.map(|l| ("location", l.to_string())).into_iter().chain(c.map(|c| ("customer", c.to_string()))).collect()
    }
}

/// The pictures OvrC's page has for a button that are known.
const ICONS: [&str; 3] = ["reset", "tv", "accesspoint"];
/// How long a button cannot be pressed again, in seconds.
const RESTS: [i64; 6] = [60, 120, 180, 240, 300, 600];
const PLANS: [(&str, &str); 2] = [("C4-ASSIST", "Assist"), ("C4-ASSIST-PREMIUM", "Premium")];
/// What a group may do, with OvrC's name for it.
const MAY: [(&str, &str, &str); 4] = [("admin", "hasAdministrationActions", "manage the company"), ("delete", "hasDeleteActions", "delete"), ("cameras", "hasSurveillanceActions", "see cameras"), ("firmware", "hasFirmwareUpdates", "update devices")];

pub(crate) fn email(s: &str) -> AreaResult<String> {
    let s = s.trim();
    let good = s.len() <= 254 && !s.chars().any(|c| c.is_whitespace() || c.is_control()) && s.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.starts_with('.') && !b.ends_with('.') && !b.contains('@'));
    if good { Ok(s.to_string()) } else { Err(bad("This is not an email address.")) }
}
fn texts(a: &Args, k: &str) -> AreaResult<Vec<String>> {
    match a.get(k).filter(|v| !v.is_null()) {
        None => Ok(Vec::new()),
        Some(v) => v.as_array().and_then(|l| l.iter().map(|x| x.as_str().map(str::to_string)).collect()).ok_or_else(|| bad(format!("\"{k}\" is a list of ids."))),
    }
}
fn ids(a: &Args, k: &str) -> AreaResult<Vec<String>> {
    texts(a, k)?.into_iter().map(|s| Id::new(&s).map(|i| i.to_string())).collect()
}

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let customer = || Id::new(a.str("customer")?);
    let location = || Id::new(a.str("location")?);
    let ext = |k: &str| Ext::new(a.str(k)?);
    let reach = || -> AreaResult<Reach> {
        let r = Reach { all: a.bool_or("all", false)?, locations: ids(a, "locations")?, cameras: a.bool_or("cameras", false)? };
        if !r.all && r.locations.is_empty() { Err(bad("Choose at least one location, or all of them.")) } else { Ok(r) }
    };
    let plan = || -> AreaResult<Option<&'static str>> {
        a.opt_str("plan")?.map(|p| PLANS.iter().find(|x| x.0 == p).map(|x| x.0).ok_or_else(|| bad("The plan is C4-ASSIST or C4-ASSIST-PREMIUM, or nothing."))).transpose()
    };
    Ok(Some(match op {
        "client_invite" => Todo::Invite { customer: customer()?, email: email(a.str("email")?)?, reach: reach()? },
        "client_invite_again" => Todo::InviteAgain { customer: customer()?, person: ext("person")? },
        "client_reach" => Todo::Person { customer: customer()?, person: ext("person")?, reach: reach()? },
        "client_change" => {
            let (n, on) = (a.opt_str("name")?.map(|n| label(n, 64)).transpose()?, a.opt_bool("on")?);
            if n.is_none() && on.is_none() {
                return Err(bad("Give a new name, or on."));
            }
            Todo::SignIn { customer: customer()?, person: ext("person")?, name: n, on }
        }
        "client_delete" => Todo::PersonGone { customer: customer()?, person: ext("person")? },
        "client_buttons" => Todo::ButtonsOn { customer: customer()?, on: a.bool("on")? },
        "button_new" | "button_change" => {
            let (icon, rest) = (a.str_or("icon", "reset")?, a.i64_or("rest", 60)?);
            if !RESTS.contains(&rest) {
                return Err(bad("rest is 60, 120, 180, 240, 300 or 600 seconds."));
            }
            if !ICONS.contains(&icon) && op == "button_new" {
                return Err(bad("icon is reset, tv or accesspoint."));
            }
            let steps = a.value("steps")?.as_array().filter(|l| (1..=5).contains(&l.len())).ok_or_else(|| bad("A button has 1 to 5 steps."))?;
            let steps: Vec<Value> = steps.iter().map(|s| {
                let d = Id::new(s["device"].as_str().unwrap_or(""))?;
                let act = label(s["do"].as_str().unwrap_or(""), 64)?;
                let wait = s.get("wait").and_then(Value::as_i64).unwrap_or(0);
                if !(0..=600).contains(&wait) {
                    return Err(bad("wait is 0 to 600 seconds."));
                }
                let mut b = json!({ "action": act, "continueOnFail": true, "delay": wait, "deviceId": d.as_str() });
                for k in ["outlets", "ports"] {
                    if let Some(l) = s.get(k).filter(|l| l.as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|n| n.is_i64() || n.is_string()))) {
                        b[k] = l.clone();
                    }
                }
                Ok(b)
            }).collect::<AreaResult<_>>()?;
            let l = location()?;
            let body = json!({ "locationId": l.as_str(), "name": label(a.str("name")?, 32)?, "icon": icon, "delayAfterRun": rest, "steps": steps });
            Todo::Button { location: l, button: if op == "button_change" { Some(ext("button")?) } else { None }, body }
        }
        "button_place" => Todo::ButtonPlace { location: location()?, button: ext("button")?, place: Some(a.i64("place")?).filter(|p| (0..=100).contains(p)).ok_or_else(|| bad("place is 0 or more."))? },
        "button_delete" => Todo::ButtonGone { location: location()?, button: ext("button")? },
        "button_run" => Todo::ButtonRun { location: location()?, button: ext("button")? },
        "plan_new" => Todo::PlanUp { location: location()?, plan: plan()?, no_assist: a.bool_or("no_assist", false)? },
        "plan_mail_again" => Todo::PlanAgain { location: location()? },
        "plan_four" => Todo::PlanFour { location: location()?, plan: plan()? },
        "customer_data" => Todo::HisData { customer: customer()? },
        "group_new" | "group_change" => {
            let mut set = json!({});
            if let Some(n) = a.opt_str("name")? {
                set["name"] = json!(label(n, 64)?);
            }
            if let Some(n) = a.opt_str("about")? {
                set["description"] = json!(n.trim().chars().take(200).collect::<String>());
            }
            for (k, of, _) in MAY {
                if let Some(b) = a.opt_bool(k)? {
                    set[of] = json!(b);
                }
            }
            if let Some(b) = a.opt_bool("all")? {
                set["hasAllCustomers"] = json!(b);
            }
            for (k, of) in [("customers", "customerIds"), ("locations", "locationIds")] {
                if a.get(k).is_some_and(|v| !v.is_null()) {
                    set[of] = json!(ids(a, k)?);
                }
            }
            if a.get("people").is_some_and(|v| !v.is_null()) {
                set["userIds"] = json!(texts(a, "people")?);
            }
            if op == "group_new" && set["name"].is_null() || set == json!({}) {
                return Err(bad("Give a name, or what is different."));
            }
            Todo::Group { group: if op == "group_change" { Some(ext("group")?) } else { None }, set }
        }
        "group_delete" => Todo::GroupGone { group: ext("group")? },
        "colleague_change" => Todo::Colleague { person: ext("person")?, first: label(a.str("first")?, 64)?, last: label(a.str("last")?, 64)? },
        "colleague_mail_again" => Todo::ColleagueAgain { person: ext("person")? },
        "colleague_delete" => Todo::ColleagueGone { person: ext("person")? },
        "company_owner" => Todo::Owner { person: ext("person")?, groups: texts(a, "groups")? },
        "dealer_link" => Todo::Dealer { user: label(a.str("user")?, 128)?, password: Some(secret(a.str("password_secret")?)?) },
        "dealer_unlink" => Todo::Dealer { user: label(a.str("user")?, 128)?, password: None },
        _ => return Ok(None),
    }))
}

fn person_id(v: &Value) -> Option<String> {
    ["userId", "id", "connectUserId", "ovrcConnectUserId"].iter().find_map(|k| text(v, k))
}
fn full_name(v: &Value) -> String {
    let n = [text(v, "firstName"), text(v, "lastName")].into_iter().flatten().collect::<Vec<_>>().join(" ");
    if n.is_empty() { text(v, "name").or_else(|| mail(v)).unwrap_or_else(|| "Somebody without a name".into()) } else { n }
}
fn mail(v: &Value) -> Option<String> {
    ["email", "username", "userName"].iter().find_map(|k| text(v, k))
}
fn items(v: &Value) -> AreaResult<Vec<Value>> {
    Ok(rows(layer(v), &["items", "commands", "data"])?.clone())
}
fn whole_list() -> Vec<(&'static str, String)> {
    vec![("filter", String::new()), ("fields", String::new()), ("offset", "0".into()), ("limit", "1000".into()), ("sort", "name:asc".into())]
}
/// The body of a group that goes back whole, as OvrC's page makes it from what it read.
fn group_body(g: &Value, people: &[Value]) -> Value {
    let flag = |k: &str| json!(is(g, k) == Some(true));
    let name = text(g, "name").unwrap_or_default();
    let has = |u: &&Value| u["groups"].as_array().into_iter().flatten().any(|x| x.as_str() == Some(&name));
    let customers = g["customers"].as_array().cloned().unwrap_or_default();
    let (all, some): (Vec<&Value>, Vec<&Value>) = customers.iter().partition(|c| is(c, "hasAllLocations") != Some(false));
    let mut b = json!({
        "name": name, "description": text(g, "description").unwrap_or_default(),
        "hasAdministrationActions": flag("hasAdministrationActions"), "hasDeleteActions": flag("hasDeleteActions"), "hasSurveillanceActions": flag("hasSurveillanceActions"),
        "hasAllCustomers": is(g, "hasAllCustomers") == Some(true) || is(g, "hasAdministrationActions") == Some(true),
        "userIds": people.iter().filter(has).filter_map(person_id).collect::<Vec<_>>(),
        "customerIds": all.iter().filter_map(|c| text(c, "customerId")).collect::<Vec<_>>(),
        "locationIds": some.iter().flat_map(|c| c["locations"].as_array().into_iter().flatten()).filter_map(|l| text(l, "locationId")).collect::<Vec<_>>(),
    });
    if let Some(f) = is(g, "hasFirmwareUpdates") {
        b["hasFirmwareUpdates"] = json!(f);
    }
    b
}

impl Desk {
    async fn app_people(&self, c: &Id, again: bool) -> AreaResult<Option<Vec<Value>>> {
        self.look_soft(&format!("client:{c}"), Rest::AppPeople, &[], &[("customerId", c.to_string())], again).await?.map(|v| items(&v)).transpose()
    }
    async fn buttons(&self, l: &Id, again: bool) -> AreaResult<Option<Vec<Value>>> {
        self.look_soft(&format!("buttons:{l}"), Rest::Buttons, &[], &[("locationId", l.to_string()), ("limit", "100".into())], again).await?.map(|v| items(&v)).transpose()
    }
    async fn colleagues(&self, again: bool) -> AreaResult<Vec<Value>> {
        items(&self.look("people", Rest::People, &[], &whole_list(), again).await?)
    }
    async fn my_groups(&self, again: bool) -> AreaResult<Vec<Value>> {
        items(&self.look("people", Rest::Groups, &[], &whole_list(), again).await?)
    }
    /// The name of a customer of yours.
    async fn client_name(&self, c: &Id) -> AreaResult<(String, Vec<(String, String)>)> {
        let all = self.all_customers(false).await?;
        let c = all.list.iter().find(|x| x.id == c.as_str()).ok_or_else(|| AreaError::not_found("OvrC does not show this customer in your account."))?;
        Ok((c.name.clone(), c.locations.iter().map(|l| (l.id.clone(), l.name.clone())).collect()))
    }

    // --------------------------------------------------------------- what the screen asks

    pub(super) async fn client(&self, a: &Args) -> AreaResult {
        let (c, again) = (Id::new(a.str("customer")?)?, a.bool_or("again", false)?);
        let (name, places) = self.client_name(&c).await?;
        let people = self.app_people(&c, again).await?;
        let word = |id: &str| places.iter().find(|p| p.0 == id).map(|p| p.1.clone());
        let told = people.iter().flatten().filter_map(|p| Some(json!({
            "person": person_id(p)?, "name": full_name(p), "email": mail(p), "status": text(p, "status"), "all": is(p, "allLocations"), "cameras": text(p, "applications").map(|a| a.contains("luma")),
            "locations": p["locations"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_string).or_else(|| text(l, "locationId"))).map(|l| json!({ "id": l, "name": word(&l) })).collect::<Vec<_>>(),
        }))).collect::<Vec<_>>();
        let says = match &people { None => "OvrC says nothing about the app of this customer.".to_string(), Some(l) if l.is_empty() => "Nobody of this customer has the OvrC app yet.".into(), Some(l) if l.len() == 1 => "1 person of this customer has the OvrC app.".into(), Some(l) => format!("{} people of this customer have the OvrC app.", l.len()) };
        Ok(json!({ "at": now(), "customer": { "id": c.as_str(), "name": name }, "known": people.is_some(), "people": told, "locations": places.iter().map(|p| json!({ "id": p.0, "name": p.1 })).collect::<Vec<_>>(), "says": says }))
    }
    pub(super) async fn client_page(&self, a: &Args) -> AreaResult {
        let (l, again) = (Id::new(a.str("location")?)?, a.bool_or("again", false)?);
        let place = self.place(&l).await?;
        let key = format!("buttons:{l}");
        let all = self.buttons(&l, again).await?;
        let gear = self.look_soft(&key, Rest::AppGear, &[], &[("locationId", l.to_string()), ("limit", "200".into()), ("offset", "0".into())], again).await?.and_then(|v| items(&v).ok()).unwrap_or_default();
        let acts = self.look_soft(&key, Rest::AppActs, &[], &[("limit", "50".into()), ("locationId", l.to_string())], again).await?.and_then(|v| items(&v).ok());
        let word = |id: &Value| gear.iter().find(|g| g["deviceId"] == *id).and_then(|g| text(g, "deviceName"));
        let steps = |b: &Value| b["steps"].as_array().into_iter().flatten().map(|s| json!({ "device": s["deviceId"], "name": word(&s["deviceId"]), "do": s["action"], "wait": s["delay"], "outlets": s["outlets"], "ports": s["ports"] })).collect::<Vec<_>>();
        let says = match &all { None => "OvrC says nothing about buttons for this house.".to_string(), Some(l) if l.is_empty() => "The customer has no buttons yet. With one he can restart his TV himself, without calling you.".into(), Some(l) if l.len() == 1 => "1 button.".into(), Some(l) => format!("{} buttons.", l.len()) };
        Ok(json!({
            "at": now(), "location": { "id": place.id, "name": place.name }, "known": all.is_some(), "says": says,
            "buttons": all.iter().flatten().filter_map(|b| Some(json!({ "button": text(b, "commandId").or_else(|| text(b, "id"))?, "name": text(b, "name"), "icon": text(b, "icon"), "rest": number(b, "delayAfterRun"), "place": number(b, "displayOrder"), "steps": steps(b) }))).collect::<Vec<_>>(),
            "devices": gear.iter().filter_map(|g| Some(json!({ "device": text(g, "deviceId")?, "name": text(g, "deviceName"), "can": g["actions"]["commands"].as_array().into_iter().flatten().filter_map(|c| c.as_str().map(str::to_string).or_else(|| text(c, "action")).or_else(|| text(c, "name"))).collect::<Vec<_>>() }))).collect::<Vec<_>>(),
            "history": acts.map(|l| l.iter().map(|x| json!({ "at": text(x, "dateTime"), "says": text(x, "display"), "who": text(&x["details"], "name") })).collect::<Vec<_>>()),
            "icons": ICONS, "rests": RESTS,
        }))
    }
    pub(super) async fn plan(&self, a: &Args) -> AreaResult {
        let (l, again) = (Id::new(a.str("location")?)?, a.bool_or("again", false)?);
        let place = self.place(&l).await?;
        let key = format!("plan:{l}");
        let ask = [("locationId", l.to_string())];
        let on = [l.as_str()];
        let now_ = self.look_soft(&key, Rest::PlanNow, &on, &[], again).await?;
        let all = self.look_soft(&key, Rest::Plans, &[], &ask, again).await?;
        let old = self.look_soft(&key, Rest::PlanOld, &on, &[], again).await?;
        let up = self.look_soft(&key, Rest::PlanUp, &on, &[], again).await?;
        let list = |v: &Option<Value>| v.as_ref().map(|v| items(v).map(|l| l.iter().map(info).filter(|l| !l.is_empty()).collect::<Vec<_>>()).unwrap_or_else(|_| vec![info(layer(v))]));
        let told = |v: &Option<Value>| json!(list(v).map(|l| l.into_iter().map(|r| r.into_iter().map(|(k, v)| json!({ "label": k, "value": v })).collect::<Vec<_>>()).collect::<Vec<_>>()));
        Ok(json!({
            "at": now(), "location": { "id": place.id, "name": place.name }, "plan": told(&now_), "all": told(&all), "old": told(&old), "newer": told(&up),
            "plans": PLANS.map(|p| json!({ "plan": p.0, "name": p.1 })),
            "says": if now_.is_none() && all.is_none() && old.is_none() { "OvrC says nothing about the plan of this system." } else { "What this system has now. What a plan costs OvrC does not say here." },
        }))
    }
    pub(super) async fn people(&self, a: &Args) -> AreaResult {
        let again = a.bool_or("again", false)?;
        let (people, groups) = (self.colleagues(again).await?, soft(self.my_groups(again).await)?);
        let me = self.my_id().await?;
        let group = |g: &Value| Some(json!({
            "group": text(g, "groupId").or_else(|| text(g, "id"))?, "name": text(g, "name"), "about": text(g, "description"), "people": number(g, "userCount"), "customers": number(g, "customerCount"),
            "all": is(g, "hasAllCustomers"), "may": MAY.iter().filter(|m| is(g, m.1) == Some(true)).map(|m| m.0).collect::<Vec<_>>(), "says": MAY.iter().filter(|m| is(g, m.1) == Some(true)).map(|m| m.2).collect::<Vec<_>>().join(", "),
            "reaches": g["customers"].as_array().map(|l| l.iter().filter_map(|c| Some(json!({ "customer": text(c, "customerId")?, "name": text(c, "name").or_else(|| text(c, "customerName")), "all": is(c, "hasAllLocations") != Some(false) }))).collect::<Vec<_>>()),
        }));
        Ok(json!({
            "at": now(), "says": if people.len() == 1 { "1 person works with your company in OvrC.".to_string() } else { format!("{} people work with your company in OvrC.", people.len()) },
            "people": people.iter().filter_map(|p| { let id = person_id(p)?; Some(json!({ "me": me.as_deref() == Some(id.as_str()), "person": id, "name": full_name(p), "first": text(p, "firstName"), "last": text(p, "lastName"), "email": mail(p), "status": text(p, "status"), "groups": p["groups"] })) }).collect::<Vec<_>>(),
            "groups": groups.map(|l| l.iter().filter_map(group).collect::<Vec<_>>()),
        }))
    }
    async fn my_id(&self) -> AreaResult<Option<String>> {
        let g = self.got("me", 1800, false, crate::wire::Call::Me, crate::way::Tries::Patient).await?;
        let inner = ["user", "data", "item", "me"].iter().filter_map(|k| g.v.get(*k));
        Ok(std::iter::once(&g.v).chain(inner).find_map(|v| text(v, "userId")))
    }
    /// Who reaches which location, by group. OvrC wants it asked like a change, so only on a click.
    pub(super) async fn group_reach(&self, a: &Args) -> AreaResult {
        let g: Vec<String> = texts(a, "groups")?.into_iter().map(|g| Ext::new(&g).map(|_| g)).collect::<AreaResult<_>>()?;
        if g.is_empty() {
            return Err(bad("Choose at least one group."));
        }
        let v = self.look_once(Rest::GroupReach, &[], &[], Some(json!({ "groupIds": g }))).await?;
        Ok(json!({ "at": now(), "rows": info(layer(&v)).into_iter().map(|(k, v)| json!({ "label": k, "value": v })).collect::<Vec<_>>() }))
    }
    /// Is this address free for a new colleague? It is never asked about a customer.
    pub(super) async fn colleague_free(&self, a: &Args) -> AreaResult {
        let e = email(a.str("email")?)?;
        self.not_a_customer(&e).await?;
        let v = self.look_once(Rest::PersonFree, &[], &[], Some(json!({ "username": e }))).await?;
        Ok(json!({ "at": now(), "rows": info(layer(&v)).into_iter().map(|(k, v)| json!({ "label": k, "value": v })).collect::<Vec<_>>(), "says": "OvrC answered. A new colleague is invited on OvrC's own page: what that call needs is not known here." }))
    }
    async fn not_a_customer(&self, e: &str) -> AreaResult<()> {
        let all = self.all_customers(false).await?;
        if all.list.iter().any(|c| mail(&c.card).is_some_and(|m| m.eq_ignore_ascii_case(e))) {
            return Err(AreaError::conflict("This is the address of a customer of yours. He would become one of your people. Nothing was sent."));
        }
        Ok(())
    }
    /// The link with which a colleague opens his account. Whoever has it is in, so it is shown once.
    pub(super) async fn colleague_link(&self, a: &Args) -> AreaResult {
        let e = email(a.str("email")?)?;
        self.not_a_customer(&e).await?;
        if !self.colleagues(true).await?.iter().any(|p| mail(p).is_some_and(|m| m.eq_ignore_ascii_case(&e))) {
            return Err(AreaError::not_found("Nobody of your company has this address."));
        }
        let v = self.look_once(Rest::PersonLink, &[], &[("email", e)], None).await?;
        let l = text(layer(&v), "activationLink").or_else(|| text(&v, "activationLink")).ok_or_else(|| AreaError::not_found("OvrC gave no link. He may be in already."))?;
        Ok(json!({ "at": now(), "link": l, "says": "Give it to nobody but him. It is not kept here." }))
    }

    // --------------------------------------------------------------- what changes something

    pub(super) async fn people_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        let any = Any::People(Box::new(t.clone()));
        let own = |k: &str| first_time(&format!("do it on OvrC's own page: {k}."));
        match t {
            Todo::Invite { customer, .. } | Todo::InviteAgain { customer, .. } | Todo::Person { customer, .. } | Todo::SignIn { customer, .. } | Todo::PersonGone { customer, .. } | Todo::ButtonsOn { customer, .. } | Todo::HisData { customer } => {
                let (name, places) = self.client_name(customer).await?;
                let base = Step { name: name.clone(), busy: customer.to_string(), stale: vec![format!("client:{customer}")], ..Default::default() };
                let page = own("the customer, Client Services");
                let reach = |r: &Reach| -> AreaResult<(Value, String)> {
                    let l: Vec<&String> = r.locations.iter().map(|l| places.iter().find(|p| p.0 == *l).map(|p| &p.1).ok_or_else(|| bad("This location does not belong to this customer."))).collect::<AreaResult<_>>()?;
                    let w = if r.all { "all his locations".to_string() } else { l.iter().map(|l| format!("\"{l}\"")).collect::<Vec<_>>().join(", ") };
                    Ok((json!({ "allLocations": r.all, "locations": if r.all { Vec::new() } else { r.locations.clone() } }), format!("{w}{}", if r.cameras { ", with the cameras" } else { ", without the cameras" })))
                };
                let app = |c: bool| if c { "connect+luma" } else { "connect" };
                let one = |all: &[Value], p: &Ext| all.iter().find(|x| person_id(x).as_deref() == Some(p.as_str())).cloned().ok_or_else(|| AreaError::not_found("OvrC does not know this person any more. Press Refresh."));
                match t {
                    Todo::Invite { email: e, reach: r, .. } => {
                        if self.app_people(customer, true).await?.iter().flatten().any(|p| mail(p).is_some_and(|m| m.eq_ignore_ascii_case(e))) {
                            return Err(bad("He has the app already. Send him the mail again instead."));
                        }
                        let (access, w) = reach(r)?;
                        let s = Step { body: json!({ "username": e, "applications": app(r.cameras), "customerId": customer.as_str(), "locationsAccess": access }), says: format!("Invite {e} to the OvrC app of \"{name}\"? He sees {w}."), warnings: vec![format!("OvrC mails him an invitation at once: {e}. It cannot be called back."), page], typed: Some(e.clone()), ..base };
                        let went = self.step(&any, Rest::AppAdd, s, &said).await?;
                        let there = self.app_people(customer, true).await?.map(|l| l.iter().any(|p| mail(p).is_some_and(|m| m.eq_ignore_ascii_case(e))));
                        Ok(told(&went, there, if there == Some(true) { "He is invited." } else { "It was sent. Look again in a minute." }, json!({ "customer": customer.as_str() })))
                    }
                    Todo::InviteAgain { person, .. } => {
                        let p = one(&self.app_people(customer, true).await?.unwrap_or_default(), person)?;
                        let m = mail(&p).ok_or_else(|| bad("OvrC does not say his address, so nobody knows whom it mails."))?;
                        let s = Step { body: json!({ "ovrcConnectUserId": person.as_str() }), says: format!("Send the invitation to the OvrC app of \"{name}\" once more?"), warnings: vec![format!("OvrC mails {m} at once."), page], typed: Some(m), ..base };
                        self.step_told(&any, Rest::AppAgain, s, &said, "The mail was sent, as far as OvrC says.").await
                    }
                    Todo::Person { person, reach: r, .. } => {
                        let p = one(&self.app_people(customer, true).await?.unwrap_or_default(), person)?;
                        let (access, w) = reach(r)?;
                        let mut b = access;
                        (b["connectUserId"], b["applications"]) = (json!(person.as_str()), json!(app(r.cameras)));
                        let s = Step { body: b, says: format!("Let {} see {w} in the OvrC app?", full_name(&p)), warnings: vec!["What he does not have any more is gone from his phone at once.".into(), page], keep: Some(("app person", customer.clone(), p.clone())), ..base };
                        self.step_told(&any, Rest::AppPerson, s, &said, "It was sent. The list shows it now.").await
                    }
                    Todo::SignIn { person, name: n, on, .. } => {
                        let v = self.look(&format!("client:{customer}"), Rest::AppSignIn, &[], &[("customerId", customer.to_string()), ("connectUserId", person.to_string())], true).await?;
                        let p = items(&v)?.into_iter().next().ok_or_else(|| AreaError::not_found("OvrC does not know this person any more. Press Refresh."))?;
                        let m = mail(&p).ok_or_else(|| bad("OvrC does not say his address, so his record cannot go back whole."))?;
                        let was = text(&p, "status").unwrap_or_else(|| "ENABLED".into());
                        let status = on.map_or(was, |o| if o { "ENABLED" } else { "DISABLED" }.to_string());
                        let new = n.clone().unwrap_or_else(|| full_name(&p));
                        let says = match on { Some(false) => format!("Close the OvrC app of {} for now?", full_name(&p)), Some(true) => format!("Open the OvrC app of {} again?", full_name(&p)), None => format!("Call {} \"{new}\" from now on?", full_name(&p)) };
                        // His password is not touched: OvrC's page sends nothing there.
                        let s = Step { body: json!({ "connectUserId": person.as_str(), "name": new, "email": m, "password": null, "status": status }), says, warnings: vec![page], keep: Some(("app sign-in", customer.clone(), p)), ..base };
                        self.step_told(&any, Rest::SetAppSignIn, s, &said, "It was sent. The list shows it now.").await
                    }
                    Todo::PersonGone { person, .. } => {
                        let p = one(&self.app_people(customer, true).await?.unwrap_or_default(), person)?;
                        let w = full_name(&p);
                        let s = Step { body: json!({ "ids": [person.as_str()] }), says: format!("Take the OvrC app of \"{name}\" away from {w}?"), warnings: vec!["He is out at once. To let him in again he has to be invited anew.".into(), page], typed: Some(w), keep: Some(("app person deleted", customer.clone(), p)), ..base };
                        let went = self.step(&any, Rest::AppGone, s, &said).await?;
                        let left = self.app_people(customer, true).await?.map(|l| !l.iter().any(|x| person_id(x).as_deref() == Some(person.as_str())));
                        Ok(told(&went, left, if left == Some(true) { "He is out." } else { "It was sent, but he is still on the list. Look again in a minute." }, json!({ "customer": customer.as_str() })))
                    }
                    Todo::ButtonsOn { on, .. } => {
                        let s = Step { body: json!({ "items": [{ "customerId": customer.as_str(), "hasCommandsEnabled": on }] }), says: format!("{} the buttons in the OvrC app of \"{name}\"?", if *on { "Show" } else { "Hide" }), warnings: vec![page], ..base };
                        self.step_told(&any, Rest::ButtonsOn, s, &said, if *on { "He sees the buttons now." } else { "The buttons are hidden. They are kept." }).await
                    }
                    _ => {
                        let s = Step { body: json!({ "customerId": customer.as_str() }), says: format!("Ask OvrC for all data it keeps about \"{name}\"?"), warnings: vec!["OvrC does not say here who gets it, how, and when. It may write to the customer.".into(), first_time("write to OvrC's support.")], typed: Some(name), ..base };
                        self.step_told(&any, Rest::HisData, s, &said, "The request was sent.").await
                    }
                }
            }
            Todo::Button { location, .. } | Todo::ButtonPlace { location, .. } | Todo::ButtonGone { location, .. } | Todo::ButtonRun { location, .. } => {
                let place = self.place(location).await?;
                let base = Step { name: place.name.clone(), busy: location.to_string(), stale: vec![format!("buttons:{location}")], ..Default::default() };
                let page = own("the house, Client Services, buttons");
                let all = self.buttons(location, true).await?.unwrap_or_default();
                let one = |b: &Ext| all.iter().find(|x| text(x, "commandId").or_else(|| text(x, "id")).as_deref() == Some(b.as_str())).cloned().ok_or_else(|| AreaError::not_found("This button is not there any more. Press Refresh."));
                let word = |b: &Value| text(b, "name").unwrap_or_else(|| "without a name".into());
                let more = json!({ "location": location.as_str() });
                match t {
                    Todo::Button { button, body, .. } => {
                        // Each step is one that this device can do, as OvrC says.
                        let gear = items(&self.look(&format!("buttons:{location}"), Rest::AppGear, &[], &[("locationId", location.to_string()), ("limit", "200".into()), ("offset", "0".into())], true).await?)?;
                        let mut steps = Vec::new();
                        for s in body["steps"].as_array().into_iter().flatten() {
                            let g = gear.iter().find(|g| g["deviceId"] == s["deviceId"]).ok_or_else(|| bad("One of these devices cannot be used for a button in this house."))?;
                            if !g["actions"]["commands"].as_array().into_iter().flatten().any(|c| *c == s["action"] || c["action"] == s["action"] || c["name"] == s["action"]) {
                                return Err(bad(format!("\"{}\" cannot do that.", text(g, "deviceName").unwrap_or_else(|| name(g)))));
                            }
                            steps.push(format!("{} \"{}\"", s["action"].as_str().unwrap_or(""), text(g, "deviceName").unwrap_or_else(|| name(g))));
                        }
                        let mut b = body.clone();
                        b["replaceIfExists"] = json!(button.is_some());
                        let n = body["name"].as_str().unwrap_or("").to_string();
                        let mut keep = None;
                        let says = match button {
                            None => format!("Give the customer at {} the button \"{n}\"? It does: {}.", place.name, steps.join(", then ")),
                            Some(id) => {
                                let old = one(id)?;
                                b["commandId"] = json!(id.as_str());
                                // A picture the program does not know stays as it is.
                                if !ICONS.contains(&body["icon"].as_str().unwrap_or("")) {
                                    b["icon"] = old["icon"].clone();
                                }
                                let says = format!("Change the button \"{}\" at {}? It is called \"{n}\" then and does: {}.", word(&old), place.name, steps.join(", then "));
                                keep = Some(("button", location.clone(), old));
                                says
                            }
                        };
                        let s = Step { body: b, says, warnings: vec!["The customer can press it as soon as it is there, also when nobody looks.".into(), page], keep, ..base };
                        let went = self.step(&any, if button.is_some() { Rest::ButtonSet } else { Rest::ButtonNew }, s, &said).await?;
                        let there = self.buttons(location, true).await?.map(|l| l.iter().any(|x| word(x) == n));
                        Ok(told(&went, there, if there == Some(true) { "The button is there." } else { "It was sent. Look again in a minute." }, more))
                    }
                    Todo::ButtonPlace { button, place: at, .. } => {
                        let b = one(button)?;
                        let s = Step { body: json!({ "commandId": button.as_str(), "displayOrder": at }), says: format!("Put the button \"{}\" at place {} for the customer at {}?", word(&b), at + 1, place.name), warnings: vec![page], ..base };
                        self.step_told(&any, Rest::ButtonPlace, s, &said, "It was sent. The list shows it now.").await
                    }
                    Todo::ButtonGone { button, .. } => {
                        let b = one(button)?;
                        let s = Step { body: json!({ "ids": [button.as_str()] }), says: format!("Delete the button \"{}\" of the customer at {}?", word(&b), place.name), warnings: vec!["He does not see it any more at once.".into(), page], typed: Some(word(&b)), keep: Some(("button deleted", location.clone(), b)), ..base };
                        let went = self.step(&any, Rest::ButtonGone, s, &said).await?;
                        let left = self.buttons(location, true).await?.map(|l| !l.iter().any(|x| text(x, "commandId").or_else(|| text(x, "id")).as_deref() == Some(button.as_str())));
                        Ok(told(&went, left, if left == Some(true) { "The button is gone." } else { "It was sent, but the button is still there. Look again in a minute." }, more))
                    }
                    Todo::ButtonRun { button, .. } => {
                        let b = one(button)?;
                        let s = Step { body: json!({ "commandId": button.as_str() }), says: format!("Press the button \"{}\" at {} now?", word(&b), place.name), warnings: vec![format!("It does {} for real: what it restarts goes off now.", match b["steps"].as_array().map_or(0, Vec::len) { 1 => "1 step".to_string(), n => format!("{n} steps") }), page], ..base };
                        self.step_told(&any, Rest::ButtonRun, s, &said, "It was pressed. What it did stands in the history in a minute.").await
                    }
                    _ => unreachable!("above"),
                }
            }
            Todo::PlanUp { location, .. } | Todo::PlanAgain { location } | Todo::PlanFour { location, .. } => {
                let place = self.place(location).await?;
                let word = |p: &Option<&str>| p.and_then(|p| PLANS.iter().find(|x| x.0 == p)).map_or("nothing chosen", |p| p.1);
                let cost = "It can cost the customer or you money, every month. OvrC does not say here how much: look at its price list first.".to_string();
                let mails = "OvrC can write to the customer about it at once.".to_string();
                let base = Step { name: place.name.clone(), busy: location.to_string(), stale: vec![format!("plan:{location}")], typed: Some(place.name.clone()), ..Default::default() };
                let page = own("the house, its plan");
                match t {
                    Todo::PlanUp { plan, no_assist, .. } => {
                        // One that is on its way already is changed, as OvrC's page does it.
                        let runs = self.look_soft(&format!("plan:{location}"), Rest::PlanUp, &[location.as_str()], &[], true).await?.is_some_and(|v| !layer(&v)["inviteStatus"].is_null() || !layer(&v)["status"].is_null());
                        let says = format!("Move the system at {} from its old plan to a newer one? Ready-made choice for the customer: {}{}.", place.name, word(plan), if *no_assist { ", and Assist is not offered to him" } else { "" });
                        let mut b = json!({ "excludeAssist": no_assist, "preselectedSubscription": plan });
                        if runs { b["resendInvite"] = json!(false) } else { b["locationId"] = json!(location.as_str()) }
                        let s = Step { on: if runs { vec![location.to_string()] } else { Vec::new() }, body: b, says, warnings: vec![cost, mails, page], ..base };
                        self.step_told(&any, if runs { Rest::PlanUpAgain } else { Rest::PlanUpSend }, s, &said, "It was sent. The plan of the house shows how far it is.").await
                    }
                    Todo::PlanAgain { .. } => {
                        let s = Step { on: vec![location.to_string()], body: json!({ "resendInvite": true }), says: format!("Send the customer at {} the mail about his new plan once more?", place.name), warnings: vec!["OvrC mails him at once.".into(), page], ..base };
                        self.step_told(&any, Rest::PlanUpAgain, s, &said, "The mail was sent, as far as OvrC says.").await
                    }
                    Todo::PlanFour { plan, .. } => {
                        let s = Step { body: json!({ "locationId": location.as_str(), "preselectedSubscription": plan }), says: format!("Start the move of the system at {} to the plan for Control4 X4? Ready-made choice for the customer: {}.", place.name, word(plan)), warnings: vec![cost, mails, page], ..base };
                        self.step_told(&any, Rest::PlanFour, s, &said, "It was sent. The plan of the house shows how far it is.").await
                    }
                    _ => unreachable!("above"),
                }
            }
            Todo::Dealer { user, password } => {
                let base = Step { name: user.clone(), busy: "company".into(), stale: vec!["mappings".into()], typed: Some(user.clone()), ..Default::default() };
                match password {
                    Some(p) => {
                        let s = Step { body: json!({ "username": user, "password": p.as_str() }), says: format!("Link the Control4 dealer sign-in \"{user}\" to your OvrC company?"), warnings: vec!["OvrC can do things with Control4 gear in the name of this sign-in then.".into(), own("your name, Company, Control4")], ..base };
                        self.step_told(&any, Rest::DealerLink, s, &said, "It was sent. The page \"Your company\" shows whether it is linked.").await
                    }
                    None => {
                        let s = Step { body: json!({ "username": user }), says: format!("Take the Control4 dealer sign-in \"{user}\" out of your OvrC company?"), warnings: vec!["Registering controllers and taking over Control4 houses stops working until it is linked again.".into(), own("your name, Company, Control4")], ..base };
                        self.step_told(&any, Rest::DealerUnlink, s, &said, "It was sent.").await
                    }
                }
            }
            _ => self.company_do(&any, t, said).await,
        }
    }

    /// Groups and colleagues.
    async fn company_do(&self, any: &Any, t: &Todo, said: Option<String>) -> AreaResult {
        let page = first_time("do it on OvrC's own page: your name, Manage Access.");
        let people = self.colleagues(true).await?;
        let base = Step { busy: "company".into(), stale: vec!["people".into()], ..Default::default() };
        let one = |p: &Ext| people.iter().find(|x| person_id(x).as_deref() == Some(p.as_str())).cloned().ok_or_else(|| AreaError::not_found("OvrC does not know this person any more. Press Refresh."));
        let me = self.my_id().await?;
        let myself = |p: &Ext| me.as_deref() == Some(p.as_str());
        match t {
            Todo::Group { group, set } => {
                let groups = self.my_groups(true).await?;
                let old = group.as_ref().map(|g| groups.iter().find(|x| text(x, "groupId").or_else(|| text(x, "id")).as_deref() == Some(g.as_str())).cloned().ok_or_else(|| AreaError::not_found("This group is not there any more. Press Refresh."))).transpose()?;
                let was = group_body(old.as_ref().unwrap_or(&json!({})), &people);
                let mut b = was.clone();
                set.as_object().into_iter().flatten().for_each(|(k, v)| b[k] = v.clone());
                // As on OvrC's page: who manages the company or sees cameras reaches all customers.
                if b["hasAdministrationActions"] == true || b["hasSurveillanceActions"] == true {
                    b["hasAllCustomers"] = json!(true);
                }
                if b["hasAllCustomers"] != true && b["customerIds"] == json!([]) && b["locationIds"] == json!([]) && set.get("customerIds").or_else(|| set.get("locationIds")).is_none() && group.is_none() {
                    return Err(bad("Say which customers this group reaches, or all of them."));
                }
                if let Some(no) = b["userIds"].as_array().into_iter().flatten().find(|u| !people.iter().any(|p| person_id(p).as_deref() == u.as_str())) {
                    return Err(bad(format!("Nobody of your company has the number {no}.")));
                }
                let n = b["name"].as_str().unwrap_or("").to_string();
                let may: Vec<&str> = MAY.iter().filter(|m| b[m.1] == true).map(|m| m.2).collect();
                let members: Vec<String> = people.iter().filter(|p| b["userIds"].as_array().is_some_and(|l| l.iter().any(|u| u.as_str() == person_id(p).as_deref()))).map(full_name).collect();
                let about = format!("It may {}. It reaches {}. In it: {}.", if may.is_empty() { "look and change, nothing more".into() } else { may.join(", ") }, if b["hasAllCustomers"] == true { "all customers".into() } else { format!("{} customers and {} locations", b["customerIds"].as_array().map_or(0, Vec::len), b["locationIds"].as_array().map_or(0, Vec::len)) }, if members.is_empty() { "nobody".into() } else { members.join(", ") });
                let (what, says) = match (group, &old) {
                    (Some(g), Some(o)) => {
                        if b == was {
                            return Err(bad("The group is like that already."));
                        }
                        b["groupId"] = json!(g.as_str());
                        (Rest::GroupSet, format!("Change the group \"{}\"? {about}", text(o, "name").unwrap_or_default()))
                    }
                    _ => {
                        if groups.iter().any(|g| text(g, "name").is_some_and(|x| x.eq_ignore_ascii_case(&n))) {
                            return Err(bad("A group has this name already."));
                        }
                        b["companyId"] = json!(self.company().await?.ok_or_else(|| AreaError::conflict("OvrC does not say which company is yours."))?);
                        (Rest::GroupNew, format!("Make the group \"{n}\"? {about}"))
                    }
                };
                let mut warnings = vec!["Your people see and lose customers by it at once.".to_string(), page];
                if let (Some(o), true) = (&old, me.is_some()) {
                    let mine = |b: &Value| b["userIds"].as_array().is_some_and(|l| l.iter().any(|u| u.as_str() == me.as_deref()));
                    if mine(&was) && (!mine(&b) || (is(o, "hasAdministrationActions") == Some(true) && b["hasAdministrationActions"] != true)) {
                        warnings.insert(0, "You are in this group yourself. You may lose the right to change it back.".into());
                    }
                }
                let keep = old.zip(self.company().await?.and_then(|c| Id::new(&c).ok())).map(|(o, c)| ("group", c, o));
                let s = Step { name: n.clone(), body: b, says, warnings, typed: Some(n.clone()), keep, ..base };
                let went = self.step(any, what, s, &said).await?;
                let there = soft(self.my_groups(true).await)?.map(|l| l.iter().any(|g| text(g, "name").as_deref() == Some(n.as_str())));
                Ok(told(&went, there, if there == Some(true) { "It was sent. The list shows the group as it is now." } else { "It was sent. Look again in a minute." }, json!({})))
            }
            Todo::GroupGone { group } => {
                let g = self.my_groups(true).await?.into_iter().find(|x| text(x, "groupId").or_else(|| text(x, "id")).as_deref() == Some(group.as_str())).ok_or_else(|| AreaError::not_found("This group is not there any more."))?;
                let n = text(&g, "name").unwrap_or_default();
                let s = Step { name: n.clone(), body: json!({ "ids": [group.as_str()] }), says: format!("Delete the group \"{n}\"?"), warnings: vec!["Whoever is only in this group reaches no customers any more.".into(), page], typed: Some(n), ..base };
                self.step_told(any, Rest::GroupGone, s, &said, "It was sent. The list shows it now.").await
            }
            Todo::Colleague { person, first, last } => {
                let p = one(person)?;
                let s = Step { name: full_name(&p), body: json!({ "data": { "userId": person.as_str(), "firstName": first, "lastName": last } }), says: format!("Call {} \"{first} {last}\" from now on?", full_name(&p)), warnings: vec![page], ..base };
                let went = self.step(any, Rest::PersonSet, s, &said).await?;
                let new = self.colleagues(true).await?.iter().find(|x| person_id(x).as_deref() == Some(person.as_str())).map(|x| text(x, "firstName").as_deref() == Some(first) && text(x, "lastName").as_deref() == Some(last));
                Ok(told(&went, new, if new == Some(true) { "Done." } else { "It was sent. Look again in a minute." }, json!({})))
            }
            Todo::ColleagueAgain { person } => {
                let p = one(person)?;
                let m = mail(&p).ok_or_else(|| bad("OvrC does not say his address, so nobody knows whom it mails."))?;
                self.not_a_customer(&m).await?;
                let s = Step { name: full_name(&p), body: json!({ "userId": person.as_str() }), says: format!("Send {} the invitation to your company once more?", full_name(&p)), warnings: vec![format!("OvrC mails {m} at once."), page], typed: Some(m), ..base };
                self.step_told(any, Rest::PersonAgain, s, &said, "The mail was sent, as far as OvrC says.").await
            }
            Todo::ColleagueGone { person } => {
                let p = one(person)?;
                if myself(person) {
                    return Err(AreaError::conflict("This is you. Nothing was sent."));
                }
                let n = full_name(&p);
                let s = Step { name: n.clone(), body: json!({ "ids": [person.as_str()] }), says: format!("Take {n} out of your OvrC company?"), warnings: vec!["He is out at once and reaches no customer any more. To get him back he has to be invited anew.".into(), page], typed: Some(n), ..base };
                let went = self.step(any, Rest::PersonGone, s, &said).await?;
                let left = !self.colleagues(true).await?.iter().any(|x| person_id(x).as_deref() == Some(person.as_str()));
                Ok(told(&went, Some(left), if left { "He is out." } else { "It was sent, but he is still on the list. Look again in a minute." }, json!({})))
            }
            Todo::Owner { person, groups } => {
                let p = one(person)?;
                if myself(person) {
                    return Err(AreaError::conflict("The company is yours already, or it is somebody else's to give. Nothing was sent."));
                }
                let all = self.my_groups(true).await?;
                let names: Vec<String> = groups.iter().map(|g| all.iter().find(|x| text(x, "groupId").or_else(|| text(x, "id")).as_deref() == Some(g)).and_then(|x| text(x, "name")).ok_or_else(|| bad("One of these groups is not there any more."))).collect::<AreaResult<_>>()?;
                let n = full_name(&p);
                let s = Step { name: n.clone(), body: json!({ "newOwnerUserId": person.as_str(), "transferOwnerToGroupIds": groups }), says: format!("Give your whole OvrC company to {n}? You are in {} afterwards.", if names.is_empty() { "no group".into() } else { format!("the group {}", names.join(", ")) }), warnings: vec!["Only he can give it back. You may lose every customer in OvrC.".into(), page], typed: Some(n), ..base };
                self.step_told(any, Rest::OwnerNew, s, &said, "It was sent. The company belongs to him now, as far as OvrC says.").await
            }
            _ => unreachable!("above"),
        }
    }
}
