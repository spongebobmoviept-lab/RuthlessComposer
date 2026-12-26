//! Your own OvrC: what it tells you about, your password, its terms, your company and its reports. And what is left of a house:
//! links, light bulbs, Lynk speakers and a Lutron bridge. `native/OVRC-FULL.md`, slice 12. Not tried on a real account.
use super::av::{bad, info, secret};
use super::control::{label, plain};
use super::people::email;
use super::step::Step;
use super::{first_time, is, layer, told, Todo as Any};
use crate::house::{kind, name, rows, text};
use crate::way::Tries;
use crate::wire::{Call, Ext, Id, Rest, Secret};
use crate::{now, soft, Desk};
use c4_ctx::{json, AreaError, AreaResult, Args, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Settings { set: Vec<(&'static str, bool)> },
    Banner { banner: Ext },
    Password { old: Secret, new: Secret },
    Code { code: Secret },
    Company { set: Value },
    Logo { file: String },
    LogoGone,
    Link { location: Id, link: Option<Ext>, name: Option<String>, url: Option<String>, favorite: Option<bool> },
    LinkGone { location: Id, link: Ext },
    Flash { location: Id, group: Ext },
    Speaker { device: Id, set: Value },
    Lutron { device: Id },
}
impl Todo {
    pub fn op(&self) -> &'static str {
        match self {
            Todo::Settings { .. } => "my_settings_set",
            Todo::Banner { .. } => "banner_seen",
            Todo::Password { .. } => "password_change",
            Todo::Code { .. } => "code_sure",
            Todo::Company { .. } => "company_change",
            Todo::Logo { .. } => "company_logo",
            Todo::LogoGone => "company_logo_delete",
            Todo::Link { .. } => "house_link_set",
            Todo::LinkGone { .. } => "house_link_delete",
            Todo::Flash { .. } => "bulb_flash",
            Todo::Speaker { .. } => "lynk_set",
            Todo::Lutron { .. } => "lutron_remote",
        }
    }
    pub(super) fn whose(&self) -> Option<Id> {
        match self {
            Todo::Link { location, .. } | Todo::LinkGone { location, .. } | Todo::Flash { location, .. } => Some(location.clone()),
            _ => None,
        }
    }
    pub fn ids(&self) -> Vec<(&'static str, String)> {
        let device = if let Todo::Speaker { device, .. } | Todo::Lutron { device } = self { Some(("device", device.to_string())) } else { None };
        self.whose().map(|l| ("location", l.to_string())).into_iter().chain(device).collect()
    }
}

/// What OvrC may tell him, with its name for it.
const TELLS: [(&str, &str, &str); 6] = [
    ("on", "notificationsEnabled", "Tell me about my houses"),
    ("back", "deviceOnline", "when a device is back"),
    ("gone", "deviceOffline", "when a device is gone"),
    ("weak", "deviceDegraded", "when a device does not work well"),
    ("mail", "emailEnabled", "by mail"),
    ("app", "inAppEnabled", "in the app"),
];
const REPORTS: [&str; 3] = ["Connect", "Assist", "Premium"];
const HELP: [(&str, &str); 3] = [("phone", "phone"), ("ext", "phoneExt"), ("email", "email")];

pub(super) fn from(op: &str, a: &Args) -> AreaResult<Option<Todo>> {
    let location = || Id::new(a.str("location")?);
    let ext = |k: &str| Ext::new(a.str(k)?);
    Ok(Some(match op {
        "my_settings_set" => {
            let set: Vec<(&str, bool)> = TELLS.iter().filter_map(|t| a.opt_bool(t.0).transpose().map(|b| b.map(|b| (t.1, b)))).collect::<AreaResult<_>>()?;
            if set.is_empty() {
                return Err(bad("Say what is different."));
            }
            Todo::Settings { set }
        }
        "banner_seen" => Todo::Banner { banner: ext("banner")? },
        "password_change" => {
            let (old, new) = (secret(a.str("old_secret")?)?, secret(a.str("new_secret")?)?);
            if old == new {
                return Err(bad("The new password is the old one."));
            }
            Todo::Password { old, new }
        }
        "code_sure" => Todo::Code { code: Secret::new(a.str("code_secret")?.split_whitespace().collect::<String>()) },
        "company_change" => {
            let mut set = json!({});
            for (k, of) in [("name", "name"), ("contact", "contactName")] {
                if let Some(n) = a.opt_str(k)? {
                    set[of] = json!(label(n, if k == "name" { 50 } else { 32 })?);
                }
            }
            for k in ["help1", "help2"] {
                let Some(h) = a.get(k).filter(|v| v.is_object()) else { continue };
                let mut b = json!({});
                for (k, of) in HELP {
                    let t = h[k].as_str().unwrap_or("").trim();
                    b[of] = json!(if k == "email" && !t.is_empty() { email(t)? } else { t.chars().take(32).collect() });
                }
                set[format!("supportProfile{}", &k[4..])] = b;
            }
            if set == json!({}) {
                return Err(bad("Say what is different."));
            }
            // OvrC's page sends each of these by itself.
            if set.as_object().map_or(0, |m| m.len()) > 1 {
                return Err(bad("One thing at a time: the name, the contact or one help line."));
            }
            Todo::Company { set }
        }
        "company_logo" => Todo::Logo { file: a.str("file")?.trim().into() },
        "company_logo_delete" => Todo::LogoGone,
        "house_link_set" => {
            let url = a.opt_str("url")?.map(|u| {
                let u = u.trim();
                let good = u.len() <= 1000 && (u.starts_with("https://") || u.starts_with("http://")) && !u.chars().any(|c| c.is_whitespace() || c.is_control());
                if good { Ok(u.to_string()) } else { Err(bad("A link starts with https:// or http:// and has no spaces.")) }
            }).transpose()?;
            let (link, n) = (a.opt_str("link")?.map(Ext::new).transpose()?, a.opt_str("name")?.map(|n| label(n, 64)).transpose()?);
            if link.is_none() && (url.is_none() || n.is_none()) {
                return Err(bad("A new link needs a name and an address."));
            }
            Todo::Link { location: location()?, link, name: n, url, favorite: a.opt_bool("favorite")? }
        }
        "house_link_delete" => Todo::LinkGone { location: location()?, link: ext("link")? },
        "bulb_flash" => Todo::Flash { location: location()?, group: ext("group")? },
        "lynk_set" => {
            let mut set = json!({});
            if let Some(n) = a.opt_str("name")? {
                set["deviceName"] = json!(label(n, 32)?);
            }
            if let Some(p) = a.opt_i64("port")? {
                if !(1..=65535).contains(&p) {
                    return Err(bad("A port is 1 to 65535."));
                }
                set["webPagePort"] = json!(p);
            }
            if set == json!({}) {
                return Err(bad("Give a name or a port."));
            }
            Todo::Speaker { device: Id::new(a.str("device")?)?, set }
        }
        "lutron_remote" => Todo::Lutron { device: Id::new(a.str("device")?)? },
        _ => return Ok(None),
    }))
}

fn told_rows(v: &Value) -> Value {
    json!(info(v).into_iter().map(|(k, v)| json!({ "label": k, "value": v })).collect::<Vec<_>>())
}
/// The words of a page of OvrC, without its marks. Enough to read them; nothing of it is run or shown as a page.
pub(crate) fn words_of(html: &str) -> String {
    let (mut out, mut tag, mut hidden) = (String::new(), None::<String>, false);
    for c in html.chars() {
        match (&mut tag, c) {
            (None, '<') => tag = Some(String::new()),
            (Some(t), '>') => {
                let t = t.to_ascii_lowercase();
                let n: String = t.trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect();
                if ["style", "script"].contains(&n.as_str()) {
                    hidden = !t.starts_with('/');
                }
                if ["p", "br", "div", "li", "h1", "h2", "h3", "h4", "tr"].contains(&n.as_str()) && !out.ends_with('\n') {
                    out.push('\n');
                }
                tag = None;
            }
            (Some(t), c) => t.push(c),
            (None, _) if hidden => {}
            (None, c) if c.is_whitespace() => {
                if !out.ends_with(char::is_whitespace) {
                    out.push(' ');
                }
            }
            (None, c) => out.push(c),
        }
    }
    [("&nbsp;", " "), ("&quot;", "\""), ("&#39;", "'"), ("&rsquo;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")].iter().fold(out, |s, (a, b)| s.replace(a, b)).trim().to_string()
}
/// `(number, its words)` out of the answer about the terms.
pub(crate) fn terms_in(v: &Value, id: &str) -> AreaResult<(String, String)> {
    let one = rows(layer(v), &["items"])?.first().cloned().unwrap_or_default();
    match (text(&one, id), text(&one, "html")) {
        (Some(n), Some(h)) => Ok((n, words_of(&h))),
        _ => Err(AreaError::new(502, "strange_answer", "OvrC's terms came in another shape than the program expects. Read them on OvrC's own page.")),
    }
}
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3).flat_map(|c| {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        let at = |i: u32| T[(n >> (18 - 6 * i)) as usize & 63] as char;
        [at(0), at(1), if c.len() > 1 { at(2) } else { '=' }, if c.len() > 2 { at(3) } else { '=' }]
    }).collect()
}
/// The kind of picture and its size, out of its first bytes.
fn picture(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") { Some("image/png") } else if b.starts_with(&[0xff, 0xd8, 0xff]) { Some("image/jpeg") } else { None }
}

impl Desk {
    pub(super) async fn my_settings(&self, a: &Args) -> AreaResult {
        let again = a.bool_or("again", false)?;
        let v = self.look("me", Rest::MyChoices, &[], &[], again).await?;
        let banners = self.look_soft("me", Rest::Banners, &[], &[], again).await?;
        let l = layer(&v);
        Ok(json!({
            "at": now(), "settings": TELLS.iter().filter_map(|t| Some(json!({ "key": t.0, "label": t.2, "on": is(l, t.1)? }))).collect::<Vec<_>>(),
            "banners": banners.iter().flat_map(|v| rows(layer(v), &["items", "banners"]).cloned().unwrap_or_default()).filter_map(|b| Some(json!({ "banner": text(&b, "bannerId")?, "title": text(&b, "titleText"), "says": text(&b, "bannerText"), "url": text(&b, "callToActionUrl").filter(|u| u.starts_with("https://")) }))).collect::<Vec<_>>(),
        }))
    }
    pub(super) async fn company_page(&self, a: &Args) -> AreaResult {
        let id = self.company().await?;
        let v = self.got("company", 1800, a.bool_or("again", false)?, Call::Companies, Tries::Patient).await?;
        let all = rows(&v.v, &["items", "data"])?;
        let c = all.iter().find(|c| id.is_some() && text(c, "companyId") == id).or(all.first()).cloned().unwrap_or_default();
        let mut help: Vec<Value> = [1, 2].iter().map(|n| c[format!("supportProfile{n}")].clone()).collect();
        if let (true, Some(id)) = (help.iter().all(Value::is_null), &id) {
            if let Some(v) = self.look_soft("company", Rest::CompanyHelp, &[], &[("id", id.clone())], false).await? {
                help = [1, 2].iter().map(|n| layer(&v)[format!("supportProfile{n}")].clone()).collect();
            }
        }
        Ok(json!({ "at": now(), "name": text(&c, "name").or_else(|| text(&c, "companyName")), "contact": text(&c, "contactName"), "logo": text(&c, "logoUrl").filter(|u| u.starts_with("https://")), "help": help.iter().map(|h| json!({ "phone": text(h, "phone"), "ext": text(h, "phoneExt"), "email": text(h, "email") })).collect::<Vec<_>>(), "says": "The customer sees the name, the logo and the two help lines in his OvrC app." }))
    }
    pub(super) async fn reports(&self, a: &Args) -> AreaResult {
        let (plan, month, year) = (a.str_or("plan", "Connect")?, a.i64("month")?, a.i64("year")?);
        if !REPORTS.contains(&plan) || !(1..=12).contains(&month) || !(2015..=2100).contains(&year) {
            return Err(bad("plan is Connect, Assist or Premium; month 1 to 12."));
        }
        // OvrC counts the months from 0.
        let ask = [("plan", plan.to_string()), ("month", (month - 1).to_string()), ("year", year.to_string())];
        let v = self.look("reports", Rest::Report, &[], &ask, a.bool_or("again", false)?).await?;
        let r = &layer(&v)["results"];
        let age = self.look_soft("reports", Rest::ReportAge, &[], &[], false).await?;
        let l = |k: &str| text(&r["plan"], k);
        let plan_rows = [("total", "All"), ("new", "New"), ("canceled", "Ended"), ("upcoming30", "Renew in 30 days"), ("upcoming60", "Renew in 60 days"), ("upcoming90", "Renew in 90 days")].iter().filter_map(|(k, w)| Some(json!({ "label": w, "value": l(k)? }))).collect::<Vec<_>>();
        let tickets = [("total", "All"), ("opened", "Opened"), ("escalated", "Passed on"), ("resolved", "Solved")].iter().filter_map(|(k, w)| Some(json!({ "label": w, "value": text(&r["ticket"], k)? }))).collect::<Vec<_>>();
        let systems = r["insights"].as_array().into_iter().flatten().map(|s| json!({ "system": text(s, "systemId"), "name": text(s, "customerName").or_else(|| text(s, "name")), "rows": told_rows(s) })).collect::<Vec<_>>();
        let says = if plan_rows.is_empty() && tickets.is_empty() && systems.is_empty() { "OvrC has no report for this month." } else { "This is what OvrC counted." };
        Ok(json!({ "at": now(), "plan": plan, "month": month, "year": year, "plans": plan_rows, "tickets": tickets, "systems": systems, "age": age.map(|v| told_rows(layer(&v))), "says": says }))
    }
    /// OvrC makes a file and says where it lies. The browser opens it.
    pub(super) async fn report_file(&self, a: &Args) -> AreaResult {
        let (month, year, system) = (a.i64("month")?, a.i64("year")?, Ext::new(a.str("system")?)?);
        if !(1..=12).contains(&month) || !(2015..=2100).contains(&year) {
            return Err(bad("month is 1 to 12."));
        }
        let v = self.look_once(Rest::ReportFile, &[], &[("year", year.to_string()), ("month", (month - 1).to_string()), ("systemId", system.to_string())], None).await?;
        let url = text(&layer(&v)["results"], "url").filter(|u| u.starts_with("https://")).ok_or_else(|| AreaError::not_found("OvrC gave no file for this month."))?;
        Ok(json!({ "at": now(), "url": url }))
    }

    async fn links_of(&self, l: &Id, again: bool) -> AreaResult<Vec<Value>> {
        let v = self.look(&format!("links:{l}"), Rest::Sites, &[], &[("locationId", l.to_string())], again).await?;
        Ok(rows(layer(&v), &["items"])?.clone())
    }
    pub(super) async fn house_links(&self, a: &Args) -> AreaResult {
        let l = Id::new(a.str("location")?)?;
        let place = self.place(&l).await?;
        let all = self.links_of(&l, a.bool_or("again", false)?).await?;
        let says = match all.len() { 0 => "No links yet. Put the drawing, the photos or the manual of this house here, and everybody of your company finds them.".to_string(), 1 => "1 link.".into(), n => format!("{n} links.") };
        Ok(json!({ "at": now(), "location": { "id": place.id, "name": place.name }, "says": says, "links": all.iter().filter_map(|r| Some(json!({ "link": text(r, "id")?, "name": text(r, "name"), "url": text(r, "url"), "kind": text(r, "type"), "favorite": is(r, "isFavorite") == Some(true), "changed": text(r, "dateModified") }))).collect::<Vec<_>>() }))
    }
    pub(super) async fn bulbs(&self, a: &Args) -> AreaResult {
        let (l, again) = (Id::new(a.str("location")?)?, a.bool_or("again", false)?);
        let place = self.place(&l).await?;
        let ask = [("locationId", l.to_string())];
        let key = format!("bulbs:{l}");
        let g = self.look_soft(&key, Rest::BulbGroups, &[], &ask, again).await?;
        let r = self.look_soft(&key, Rest::BulbsReady, &[], &ask, again).await?;
        let groups: Vec<Value> = g.iter().flat_map(|v| { let v = layer(v); v["response"]["groups"].as_array().or(v["groups"].as_array()).cloned().unwrap_or_default() }).collect();
        let says = match (g.is_some(), groups.len()) { (false, _) => "OvrC knows nothing about light bulbs in this house.".to_string(), (_, 0) => "This house has no group of light bulbs in OvrC.".into(), (_, 1) => "1 group of light bulbs.".into(), (_, n) => format!("{n} groups of light bulbs.") };
        Ok(json!({ "at": now(), "location": { "id": place.id, "name": place.name }, "known": g.is_some(), "says": says, "groups": groups.iter().filter_map(|x| Some(json!({ "group": text(x, "id")?, "name": text(x, "name") }))).collect::<Vec<_>>(), "ready": r.map(|v| told_rows(layer(&v))) }))
    }
    pub(super) async fn lynk(&self, a: &Args) -> AreaResult {
        let (id, again) = (Id::new(a.str("device")?)?, a.bool_or("again", false)?);
        let (v, place) = self.his_device(&id, false).await?;
        let ask = [("deviceId", id.to_string())];
        let key = format!("lynk:{id}");
        let mut out = json!({ "at": now(), "device": id.as_str(), "name": name(&v), "location": { "id": place.id, "name": place.name } });
        let mut any = false;
        for (k, what) in [("about", Rest::Lynk), ("net", Rest::LynkNet), ("services", Rest::LynkServices)] {
            let v = self.look_soft(&key, what, &[], &ask, again).await?;
            any |= v.is_some();
            if let (true, Some(v)) = (what == Rest::LynkNet, &v) {
                out["called"] = json!(text(layer(v), "deviceName"));
                out["port"] = layer(v)["webPagePort"].clone();
            }
            out[k] = json!(v.map(|v| told_rows(layer(&v))));
        }
        out["says"] = json!(if any { "What this speaker says about itself." } else { "OvrC gets nothing about this out of it. Either it is no Lynk speaker, or it does not answer now." });
        Ok(out)
    }
    pub(super) async fn lutron(&self, a: &Args) -> AreaResult {
        let id = Id::new(a.str("device")?)?;
        let (v, place) = self.his_device(&id, false).await?;
        self.lutron_only(&v)?;
        let mac = crate::house::macs_of(&v).into_iter().min().ok_or_else(|| AreaError::not_found("OvrC does not say the MAC address of this bridge."))?;
        let p = self.look_soft(&format!("lutron:{id}"), Rest::LutronPaired, &[], &[("macAddress", crate::wire::colons(&mac))], a.bool_or("again", false)?).await?;
        Ok(json!({ "at": now(), "device": id.as_str(), "name": name(&v), "location": { "id": place.id, "name": place.name }, "paired": p.as_ref().map(|p| told_rows(layer(p))), "ovrc_says": p.as_ref().and_then(|p| text(&p["message"], "description")) }))
    }
    fn lutron_only(&self, v: &Value) -> AreaResult<()> {
        if kind(v).0.contains("LUTRON") { Ok(()) } else { Err(bad("This is no Lutron bridge.")) }
    }
    /// Would OvrC take this password? Nothing is changed by asking.
    pub(super) async fn password_good(&self, a: &Args) -> AreaResult {
        let p = secret(a.str("password_secret")?)?;
        let r = self.look_once(Rest::PasswordIs, &[], &[], Some(json!({ "password": p.as_str() }))).await;
        match r {
            Ok(_) => Ok(json!({ "good": true, "says": "OvrC takes this password." })),
            Err(e) if ["bad_question", "bad_request", "refused"].contains(&e.code.as_str()) => Ok(json!({ "good": false, "says": "OvrC does not take this password. Make it longer, with big and small letters, a digit and a sign." })),
            Err(e) => Err(e),
        }
    }

    // --------------------------------------------------------------- what changes something

    pub(super) async fn own_do(&self, t: &Todo, said: Option<String>) -> AreaResult {
        let any = Any::Own(Box::new(t.clone()));
        let me = || Step { name: "Your OvrC".into(), busy: "me".into(), stale: vec!["me".into()], ..Default::default() };
        let page = |w: &str| first_time(&format!("do it on OvrC's own page: {w}."));
        match t {
            Todo::Settings { set } => {
                let v = self.look("me", Rest::MyChoices, &[], &[], true).await?;
                let l = layer(&v);
                // The whole record goes out, so all of it has to be known.
                let mut b = json!({});
                for t in TELLS {
                    b[t.1] = json!(is(l, t.1).ok_or_else(|| AreaError::new(502, "strange_answer", "OvrC did not say all of your settings, so they cannot go back whole. Nothing was sent."))?);
                }
                let was = b.clone();
                set.iter().for_each(|(k, v)| b[*k] = json!(v));
                if b == was {
                    return Err(bad("It is like that already."));
                }
                let l: Vec<String> = TELLS.iter().filter(|t| b[t.1] != was[t.1]).map(|t| format!("\"{}\" {}", t.2, if b[t.1] == true { "on" } else { "off" })).collect();
                let s = Step { body: b.clone(), says: format!("Change what OvrC tells you: {}?", l.join(", ")), warnings: vec![page("your name, Notifications")], ..me() };
                let went = self.step(&any, Rest::SetMyChoices, s, &said).await?;
                let v = self.look_soft("me", Rest::MyChoices, &[], &[], true).await?;
                let done = v.map(|v| TELLS.iter().all(|t| layer(&v)[t.1] == b[t.1]));
                Ok(told(&went, done, if done == Some(true) { "Done." } else { "It was sent. Look again in a minute." }, json!({})))
            }
            Todo::Banner { banner } => {
                let s = Step { body: json!({ "bannerId": banner.to_string() }), says: "Put this message of OvrC away for good?".into(), ..me() };
                self.step_told(&any, Rest::BannerSeen, s, &said, "It is away.").await
            }
            Todo::Password { old, new } => {
                let who = self.engine.account.lock().unwrap().email().ok_or_else(|| AreaError::conflict("Sign in first."))?;
                let s = Step { body: json!({ "oldPassword": old.as_str(), "newPassword": new.as_str(), "username": who }), says: format!("Change the OvrC password of {who}?"), warnings: vec!["Your phone and every other place where you are signed in to OvrC want the new one then.".into(), page("your name, Password")], typed: Some(who.clone()), ..me() };
                let went = self.step(&any, Rest::PasswordSet, s, &said).await?;
                if went.clear() {
                    self.password_is_now(new.clone()).await;
                }
                Ok(told(&went, None, if went.clear() { "The password is changed, and this program knows the new one." } else { "It was sent, but OvrC gave no clear answer. If the program asks you to sign in, try the new password first." }, json!({})))
            }
            Todo::Code { code } => {
                let s = Step { body: json!({ "mfaCode": code.as_str() }), says: "Confirm the settings of your second step with this code?".into(), warnings: vec!["Begin it on OvrC's own page, your name, Security: this only sends the code.".into(), page("your name, Security")], ..me() };
                self.step_told(&any, Rest::CodeSure, s, &said, "The code was sent.").await
            }
            Todo::Company { set } => {
                let id = self.company().await?.ok_or_else(|| AreaError::conflict("OvrC does not say which company is yours."))?;
                let old = self.company_page(&Args::new(json!({ "again": true }))).await?;
                let mut b = set.clone();
                b["companyId"] = json!(id);
                let words: Vec<String> = set.as_object().into_iter().flatten().map(|(k, v)| match k.as_str() {
                    "name" => format!("the company is called \"{}\" instead of \"{}\"", v.as_str().unwrap_or(""), old["name"].as_str().unwrap_or("")),
                    "contactName" => format!("the name beside it is \"{}\"", v.as_str().unwrap_or("")),
                    k => { let l: Vec<String> = HELP.iter().filter_map(|h| text(v, h.1)).collect(); format!("help line {} is {}", &k[14..], if l.is_empty() { "empty".into() } else { l.join(", ") }) }
                }).collect();
                let mut warnings = vec!["Every customer sees it in his OvrC app.".to_string()];
                if set.get("name").is_some() {
                    warnings.push("A customer who chooses his dealer at Control4 has to type the new name letter by letter.".into());
                }
                warnings.push(page("your name, Company"));
                let s = Step { name: "Your company".into(), busy: "company".into(), body: b, says: format!("Change your company in OvrC: {}?", words.join("; ")), warnings, typed: set["name"].as_str().map(str::to_string), keep: Id::new(&id).ok().map(|i| ("company", i, old)), stale: vec!["company".into()], ..Default::default() };
                let went = self.step(&any, Rest::CompanySet, s, &said).await?;
                Ok(told(&went, None, "It was sent. The page shows your company as it is now.", json!({})))
            }
            Todo::Logo { file } => {
                let path = std::path::Path::new(file);
                let size = std::fs::metadata(path).map_err(|_| AreaError::not_found("This picture is not there."))?.len();
                if size == 0 || size > 2 << 20 {
                    return Err(bad("OvrC takes a picture of 2 MB at most."));
                }
                let b = std::fs::read(path).map_err(|_| AreaError::not_found("This picture cannot be read."))?;
                let kind = picture(&b).ok_or_else(|| bad("OvrC takes a PNG or a JPEG picture. It is best 350 wide and 150 high."))?;
                let n = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let s = Step { name: "Your company".into(), busy: "company".into(), body: json!({ "file": format!("data:{kind};base64,{}", base64(&b)), "originalName": n, "type": kind, "size": b.len() }), says: format!("Make \"{n}\" the logo of your company in OvrC?"), warnings: vec!["Every customer sees it in his OvrC app.".into(), page("your name, Company")], stale: vec!["company".into()], ..Default::default() };
                self.step_told(&any, Rest::LogoSet, s, &said, "The logo was sent. The page shows it now.").await
            }
            Todo::LogoGone => {
                let s = Step { name: "Your company".into(), busy: "company".into(), says: "Take the logo of your company out of OvrC?".into(), warnings: vec!["Your customers see OvrC's own logo in the app then. The picture does not come back by itself.".into(), page("your name, Company")], stale: vec!["company".into()], ..Default::default() };
                self.step_told(&any, Rest::LogoGone, s, &said, "The logo is gone.").await
            }
            Todo::Link { location, .. } | Todo::LinkGone { location, .. } => {
                let place = self.place(location).await?;
                let all = self.links_of(location, true).await?;
                let one = |l: &Ext| all.iter().find(|r| text(r, "id").as_deref() == Some(l.as_str())).cloned().ok_or_else(|| AreaError::not_found("This link is not there any more. Press Refresh."));
                let base = Step { name: place.name.clone(), busy: location.to_string(), stale: vec![format!("links:{location}")], warnings: vec![page("the house, Resources")], ..Default::default() };
                match t {
                    Todo::LinkGone { link, .. } => {
                        let r = one(link)?;
                        let n = text(&r, "name").unwrap_or_else(|| "without a name".into());
                        let s = Step { body: json!({ "id": link.as_str(), "locationId": location.as_str() }), says: format!("Delete the link \"{n}\" of {}?", place.name), typed: Some(n), keep: Some(("link deleted", location.clone(), r)), ..base };
                        let went = self.step(&any, Rest::SiteGone, s, &said).await?;
                        let left = soft(self.links_of(location, true).await)?.map(|l| !l.iter().any(|r| text(r, "id").as_deref() == Some(link.as_str())));
                        Ok(told(&went, left, if left == Some(true) { "The link is gone. What it leads to is still there." } else { "It was sent. Look again in a minute." }, json!({ "location": location.as_str() })))
                    }
                    Todo::Link { link: Some(l), name: n, url, favorite, .. } => {
                        let r = one(l)?;
                        // The whole record goes back, with the changed fields in it.
                        let b = json!({ "id": r["id"], "name": n.clone().or_else(|| text(&r, "name")), "type": text(&r, "type").unwrap_or_else(|| "link".into()), "url": url.clone().or_else(|| text(&r, "url")), "locationId": location.as_str(), "isFavorite": favorite.unwrap_or(is(&r, "isFavorite") == Some(true)) });
                        let s = Step { says: format!("Change the link \"{}\" of {}? It is called \"{}\" then and leads to {}.", text(&r, "name").unwrap_or_default(), place.name, b["name"].as_str().unwrap_or(""), b["url"].as_str().unwrap_or("")), body: b, keep: Some(("link", location.clone(), r)), ..base };
                        self.step_told(&any, Rest::SiteSet, s, &said, "Done. The list shows it now.").await
                    }
                    Todo::Link { name: Some(n), url: Some(u), .. } => {
                        let s = Step { body: json!({ "name": n, "url": u, "type": "link", "locationId": location.as_str(), "isFavorite": false }), says: format!("Put the link \"{n}\" to {u} at {}?", place.name), ..base };
                        let went = self.step(&any, Rest::SiteNew, s, &said).await?;
                        let there = soft(self.links_of(location, true).await)?.map(|l| l.iter().any(|r| text(r, "name").as_deref() == Some(n)));
                        Ok(told(&went, there, if there == Some(true) { "The link is there." } else { "It was sent. Look again in a minute." }, json!({ "location": location.as_str() })))
                    }
                    _ => Err(bad("A new link needs a name and an address.")),
                }
            }
            Todo::Flash { location, group } => {
                let v = self.bulbs(&Args::new(json!({ "location": location.as_str(), "again": true }))).await?;
                let g = v["groups"].as_array().into_iter().flatten().find(|g| text(g, "group").as_deref() == Some(group.as_str())).cloned().ok_or_else(|| AreaError::not_found("This group is not there any more."))?;
                let n = text(&g, "name").unwrap_or_else(|| "without a name".into());
                let s = Step { name: n.clone(), busy: location.to_string(), body: json!({ "locationId": location.as_str(), "bulb_or_group_ids": [group.as_str()], "duration": 40 }), says: format!("Let the lights \"{n}\" blink for 40 seconds?"), warnings: vec!["Whoever is in the room sees it. It ends by itself.".into(), page("the house, Bulbs")], stale: Vec::new(), ..Default::default() };
                self.step_told(&any, Rest::BulbFlash, s, &said, "They blink now, for 40 seconds.").await
            }
            Todo::Speaker { device, set } => {
                let (v, place) = self.his_device(device, said.is_some()).await?;
                self.it_answers(&v)?;
                let r = self.look(&format!("lynk:{device}"), Rest::LynkNet, &[], &[("deviceId", device.to_string())], true).await?;
                let old = layer(&r);
                if !old["interfaces"].is_array() || old["deviceName"].is_null() {
                    return Err(AreaError::new(502, "strange_answer", "This speaker did not say its whole network settings, so they cannot go back whole. Nothing was sent."));
                }
                let mut b = json!({ "deviceId": device.as_str(), "deviceName": old["deviceName"], "webPagePort": old["webPagePort"], "interfaces": old["interfaces"] });
                set.as_object().into_iter().flatten().for_each(|(k, v)| b[k] = v.clone());
                let n = name(&v);
                let l: Vec<String> = [("deviceName", "its own name"), ("webPagePort", "the port of its page")].iter().filter(|(k, _)| set.get(*k).is_some_and(|v| *v != old[*k])).map(|(k, w)| format!("{w} is {} instead of {}", plain(&b[*k]).unwrap_or_default(), plain(&old[*k]).unwrap_or_else(|| "nothing".into()))).collect();
                if l.is_empty() {
                    return Err(bad("It is like that already."));
                }
                let s = Step { name: n.clone(), busy: device.to_string(), body: b, says: format!("Change \"{n}\" at {}: {}?", place.name, l.join(", ")), warnings: vec!["All its network settings are sent again, unchanged. It can be gone for a moment.".into(), page("the device, Network")], keep: Some(("lynk", device.clone(), old.clone())), stale: vec![format!("lynk:{device}")], ..Default::default() };
                self.step_told(&any, Rest::SetLynkNet, s, &said, "It was sent. The page shows it as it is now.").await
            }
            Todo::Lutron { device } => {
                let (v, place) = self.his_device(device, said.is_some()).await?;
                self.lutron_only(&v)?;
                let n = name(&v);
                let s = Step { name: n.clone(), busy: device.to_string(), body: json!({ "deviceId": device.as_str() }), says: format!("Open \"{n}\" at {} for the Lutron app, from anywhere?", place.name), warnings: vec!["Whoever has the code can change the lights of this house. OvrC does not say for how long.".into(), page("the device, Lutron")], typed: Some(n), ..Default::default() };
                let went = self.step(&any, Rest::LutronAway, s, &said).await?;
                let code = text(&went.answer()["data"], "accessCode").or_else(|| text(went.answer(), "accessCode"));
                Ok(told(&went, None, if code.is_some() { "Type this code in the Lutron app, in Contractor Mode. It is shown once." } else { "It was sent, but OvrC gave no code." }, json!({ "code": code, "device": device.as_str() })))
            }
        }
    }
}
