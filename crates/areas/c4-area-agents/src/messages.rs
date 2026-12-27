//! Messages a script can send: Push Notification (to phones) and Email Notification.
//!
//! F5, F6 and F7 of `FACTS-TESTED-AGENTS.md`. The push agent answers nothing and says in a notice what
//! became of it; the email agent answers with the new number, 0 when it refuses. Both take a name that
//! is taken when one is renamed, so names are checked here. A variable stands in a text as
//! `${<device>::<variable>}`.

use crate::extra::{ask, changed, find, lost, send, text, try_send};
use crate::state::{child_i64, Names};
use c4_ctx::c4_core::xml::{esc, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

#[derive(Clone, Copy, PartialEq)]
enum Kind { Push, Email }
#[derive(Debug, Clone, PartialEq, Default)]
struct Msg { id: i64, name: String, to: String, subject: String, text: String, category: i64, severity: i64, attachments: Vec<(i64, i64)> }

impl Kind {
    fn of(args: &Args) -> AreaResult<Kind> {
        match args.str("kind")? { "push" => Ok(Kind::Push), "email" => Ok(Kind::Email), _ => Err(AreaError::bad_request("kind is push or email.")) }
    }
    async fn agent(self, ctx: &Ctx) -> AreaResult<i64> {
        if self == Kind::Push { find(ctx, "agent_notification", "Push Notification").await } else { find(ctx, "agent_emailnotification", "Email Notification").await }
    }
    fn word(self) -> &'static str { if self == Kind::Push { "push notification" } else { "email" } }
    fn key(self) -> &'static str { if self == Kind::Push { "push" } else { "email" } }
}
/// Inner spaces and line ends belong to the text, so nothing is trimmed.
fn raw(e: &Element, path: &str) -> String { e.find_text(path).unwrap_or("").to_string() }
impl Msg {
    fn read(kind: Kind, t: &Element) -> Msg {
        let (id, name) = (child_i64(t, "templateid").unwrap_or(0), text(t, "name"));
        if kind == Kind::Email { return Msg { id, name, to: text(t, "email/to"), subject: raw(t, "email/subject"), text: raw(t, "email/body"), ..Msg::default() } }
        Msg {
            id, name, to: String::new(), subject: raw(t, "subject"), text: raw(t, "message"), category: child_i64(t, "category").unwrap_or(0), severity: child_i64(t, "severity").unwrap_or(0),
            attachments: t.find_all("attachments/attachment").into_iter().filter_map(|a| Some((child_i64(a, "owner")?, child_i64(a, "id")?))).collect(),
        }
    }
    fn xml(&self, kind: Kind) -> String {
        let (id, name, subject, body) = (self.id, esc(&self.name), esc(&self.subject), esc(&self.text));
        if kind == Kind::Email { return format!("<template><templateid>{id}</templateid><name>{name}</name><email><timestamp>1</timestamp><to>{}</to><subject>{subject}</subject><body>{body}</body></email></template>", esc(&self.to)) }
        let a: String = self.attachments.iter().map(|(o, i)| format!("<attachment><owner>{o}</owner><id>{i}</id></attachment>")).collect();
        format!("<template><templateid>{id}</templateid><name>{name}</name><category>{}</category><severity>{}</severity><subject>{subject}</subject><message>{body}</message><timestamp>1</timestamp><attachments>{a}</attachments></template>", self.category, self.severity)
    }
    fn json(&self, kind: Kind) -> Value {
        let mut v = json!({ "kind": kind.key(), "id": self.id, "name": self.name, "subject": self.subject, "text": self.text });
        if kind == Kind::Email { v["to"] = json!(self.to); } else {
            v["category"] = json!(self.category); v["severity"] = json!(self.severity);
            v["attachments"] = self.attachments.iter().map(|(o, i)| json!({ "owner": o, "id": i })).collect();
        }
        v
    }
}
async fn all(ctx: &Ctx, kind: Kind, agent: i64) -> AreaResult<Vec<Msg>> { Ok(send(ctx, agent, "GET_TEMPLATE_LIST", &[]).await?.iter("template").map(|t| Msg::read(kind, t)).collect()) }

/// `messages`: the messages of one kind, and for push what can be picked. The categories come from
/// Control4's service, so a controller without internet has none.
pub async fn list(ctx: &Ctx, args: &Args) -> AreaResult {
    let kind = Kind::of(args)?;
    let agent = kind.agent(ctx).await?;
    let mut v = json!({ "agent_id": agent, "kind": kind.key(), "messages": all(ctx, kind, agent).await?.iter().map(|m| m.json(kind)).collect::<Vec<_>>() });
    if kind == Kind::Push {
        for (cmd, tag, key) in [("GET_CATEGORY_LIST", "category", "categories"), ("GET_SEVERITY_LIST", "severity", "severities")] {
            let r = try_send(ctx, agent, cmd).await?;
            v[key] = r.iter(tag).filter_map(|c| Some(json!({ "id": child_i64(c, "id")?, "name": text(c, "name") }))).collect();
        }
        let names = Names::load(ctx).await?;
        let r = try_send(ctx, agent, "GET_ATTACHMENT_PROVIDER_LIST").await?;
        v["attachable"] = r.iter("attachment_provider").flat_map(|p| {
            let owner = child_i64(p, "id").unwrap_or(0);
            p.iter("attachment_type").filter_map(|t| Some(json!({ "owner": owner, "id": child_i64(t, "id")?, "name": format!("{}: {}", names.label(owner), text(t, "name")) }))).collect::<Vec<_>>()
        }).collect();
    }
    Ok(v)
}
/// The controller drops the subject and the text of an email without an address, also those it had (seen on 4.3.0), so
/// that is said before anything is sent.
pub const NO_ADDRESS: &str = "An email needs an address first. Without one the controller throws its subject and its text away.";
/// Composer asks for the same: a name, an @ and a dot behind it, several with commas.
pub fn addresses(s: &str) -> AreaResult<String> {
    let list: Vec<&str> = s.split([',', ';']).map(str::trim).filter(|a| !a.is_empty()).collect();
    if let Some(bad) = list.iter().find(|a| !a.split_once('@').is_some_and(|(n, d)| !n.is_empty() && d.contains('.') && !d.starts_with('.') && !d.ends_with('.') && !d.contains('@')) || a.contains(char::is_whitespace)) {
        return Err(AreaError::bad_request(format!("\"{bad}\" is not an email address.")));
    }
    Ok(list.join(","))
}
/// The addresses the program knows already, each with who it is: the users of the controller, the customer in the project and
/// in OvrC, and those in other emails. `now` are left out. The arguments are the answers of `agents/users`,
/// `agents/messages` and `ovrc/house`; any of them may be missing.
pub fn known_addresses(users: &Value, emails: &Value, house: &Value, now: &str) -> Vec<(String, String)> {
    let rows = |v: &Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
    let t = |v: &Value, k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let mut all: Vec<(String, String)> = vec![];
    for f in rows(house, "owner").iter().filter(|f| f["key"] == "email") { for (k, who) in [("project", "The customer, in the project"), ("ovrc", "The customer, in OvrC")] { all.push((t(f, k), who.into())) } }
    // The controller gives its own users an address that nobody reads.
    for u in rows(users, "users") { let n = t(&u, "name"); all.push((t(&u, "email"), format!("User {}", if n.is_empty() { t(&u, "username") } else { n }))) }
    for m in rows(emails, "messages") { for a in t(&m, "to").split([',', ';']) { all.push((a.trim().into(), format!("In the email {}", t(&m, "name")))) } }
    let mut seen: Vec<String> = now.split([',', ';']).map(|a| a.trim().to_lowercase()).collect();
    all.retain(|(a, _)| { let low = a.to_lowercase(); let ok = !a.is_empty() && !low.ends_with("@user.control4.com") && addresses(a).is_ok() && !seen.contains(&low); if ok { seen.push(low) } ok });
    all
}
/// `message_save`: without `id` a new one, which starts like `copy_of`. What is not given stays.
pub async fn save(ctx: &Ctx, args: &Args) -> AreaResult {
    let kind = Kind::of(args)?;
    let agent = kind.agent(ctx).await?;
    let there = all(ctx, kind, agent).await?;
    let id = args.opt_i64("id")?;
    let one = |i: i64| there.iter().find(|m| m.id == i).cloned().ok_or_else(|| AreaError::not_found(format!("There is no {} {i}.", kind.word())));
    let old = id.map(one).transpose()?;
    let new = if kind == Kind::Push { Msg { category: 1, severity: 4, ..Msg::default() } } else { Msg::default() };
    let mut m = match args.opt_i64("copy_of")? { Some(i) if id.is_none() => Msg { id: new.id, name: String::new(), ..one(i)? }, _ => old.clone().unwrap_or(new) };
    if let Some(n) = args.opt_str("name")? { m.name = n.trim().to_string(); }
    if m.name.is_empty() { return Err(AreaError::bad_request("A message needs a name.")) }
    if there.iter().any(|o| Some(o.id) != id && o.name.eq_ignore_ascii_case(&m.name)) { return Err(AreaError::conflict(format!("There is already {} called \"{}\".", if kind == Kind::Push { "a push notification" } else { "an email" }, m.name))) }
    if let Some(s) = args.opt_str("subject")? { m.subject = s.to_string(); }
    if let Some(s) = args.opt_str("text")? { m.text = s.to_string(); }
    if kind == Kind::Email {
        if let Some(s) = args.opt_str("to")? { m.to = addresses(s)?; }
        if m.to.is_empty() && !(m.subject.is_empty() && m.text.is_empty()) { return Err(AreaError::bad_request(NO_ADDRESS)) }
    } else {
        if let Some(n) = args.opt_i64("category")? { m.category = n; }
        if let Some(n) = args.opt_i64("severity")? { m.severity = n; }
        if let Some(a) = args.get("attachments").and_then(Value::as_array) { m.attachments = a.iter().filter_map(|a| Some((a["owner"].as_i64()?, a["id"].as_i64()?))).collect(); }
    }
    let (xml, number) = (m.xml(kind), m.id.to_string());
    let mut p = vec![("TEMPLATE_XML", xml.as_str())];
    // The email agent changes nothing without the number, and does not say so.
    if old.is_some() && kind == Kind::Email { p.push(("TEMPLATE_ID", &number)); }
    let cmd = if old.is_some() { "MODIFY_TEMPLATE" } else { "ADD_TEMPLATE" };
    let hear: &[&str] = match (kind, old.is_some()) { (Kind::Email, _) => &[], (_, false) => &["template_added", "add_template_failed"], _ => &["template_modified", "modify_template_failed"] };
    let (answer, notice) = if hear.is_empty() { (send(ctx, agent, cmd, &p).await?, None) } else { ask(ctx, agent, cmd, &p, hear).await? };
    if let Some(n) = notice.filter(|n| n.name.ends_with("_failed")) { return Err(AreaError::fault(cmd, n.text_content().trim())) }
    changed(ctx);
    let told = answer.descendants().find(|e| e.name == "templateid").and_then(|e| e.text.trim().parse::<i64>().ok());
    if old.is_none() && told == Some(0) { return Err(AreaError::fault(cmd, "The controller did not take the message.")) }
    let kept = all(ctx, kind, agent).await?.into_iter().find(|k| match id { Some(i) => k.id == i, None => k.name == m.name && !there.iter().any(|t| t.id == k.id) }).ok_or_else(|| lost("the message is not in the list"))?;
    let mut same = kept.clone();
    same.id = m.id;
    if same != m { return Err(lost("the message was kept differently").with_detail(kept.json(kind))) }
    let mut v = kept.json(kind);
    v["undo"] = match old { None => json!([{ "op": "message_remove", "args": { "kind": kind.key(), "id": kept.id } }]), Some(o) => json!([{ "op": "message_save", "args": o.json(kind) }]) };
    Ok(v)
}
pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let (kind, id) = (Kind::of(args)?, args.i64("id")?);
    let agent = kind.agent(ctx).await?;
    let old = all(ctx, kind, agent).await?.into_iter().find(|m| m.id == id).ok_or_else(|| AreaError::not_found(format!("There is no {} {id}.", kind.word())))?;
    let mut make = old.json(kind);
    make.as_object_mut().unwrap().remove("id");
    let kept = crate::back::keep(ctx, &format!("message:{}", kind.key()), agent, id, &old.name, make, vec![]).await;
    let hear: &[&str] = if kind == Kind::Push { &["template_deleted"] } else { &[] };
    if hear.is_empty() { send(ctx, agent, "DELETE_TEMPLATE", &[("TEMPLATE_ID", &id.to_string())]).await?; } else { ask(ctx, agent, "DELETE_TEMPLATE", &[("TEMPLATE_ID", &id.to_string())], hear).await?; }
    changed(ctx);
    if all(ctx, kind, agent).await?.iter().any(|m| m.id == id) { return Err(lost("the message is still there")) }
    Ok(kept.answer(ctx, json!({ "id": id, "removed": true })).await)
}
/// `message_send`: really sends it, now. Push says later whether it went out.
pub async fn send_now(ctx: &Ctx, args: &Args) -> AreaResult {
    let (kind, id) = (Kind::of(args)?, args.i64("id")?);
    let agent = kind.agent(ctx).await?;
    let m = all(ctx, kind, agent).await?.into_iter().find(|m| m.id == id).ok_or_else(|| AreaError::not_found(format!("There is no {} {id}.", kind.word())))?;
    if kind == Kind::Push {
        let (_, n) = ask(ctx, agent, "SEND_NOTIFICATION", &[("TEMPLATE_ID", &id.to_string())], &["notification_sent", "notification_failed"]).await?;
        return match n {
            Some(n) if n.name == "notification_failed" => Err(AreaError::fault("SEND_NOTIFICATION", n.text_content().trim())),
            Some(_) => Ok(json!({ "id": id, "name": m.name, "sent": true })),
            None => Ok(json!({ "id": id, "name": m.name, "sent": true, "note": "The controller has not said yet whether it went out." })),
        };
    }
    if m.to.is_empty() { return Err(AreaError::conflict("This email has no address yet.")) }
    let r = send(ctx, agent, "SEND_EMAIL", &[("EMAIL_XML", &m.xml(kind))]).await?;
    let said = r.descendants().find(|e| e.name == "success").map(|e| e.text.trim().to_string()).filter(|t| !t.is_empty());
    Ok(json!({ "id": id, "name": m.name, "sent": true, "note": said.unwrap_or_else(|| "Look in the mailbox. The controller does not say whether it arrived.".into()) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_records_survive_reading_and_writing() {
        let push = Msg { id: 2, name: "Leak".into(), subject: "Water".into(), text: "Level is ${100001::26} & rising".into(), category: 1, severity: 3, attachments: vec![(9, 4)], ..Msg::default() };
        assert_eq!(Msg::read(Kind::Push, &Element::parse(&push.xml(Kind::Push)).unwrap()), push);
        let mail = Msg { id: 1, name: "Leak by mail".into(), to: "a@example.invalid,b@example.invalid".into(), subject: "Water".into(), text: "Two\nlines ".into(), ..Msg::default() };
        assert_eq!(Msg::read(Kind::Email, &Element::parse(&mail.xml(Kind::Email)).unwrap()), mail);
        assert_eq!((mail.json(Kind::Email)["to"].as_str(), push.json(Kind::Push)["attachments"][0]["owner"].as_i64()), (Some("a@example.invalid,b@example.invalid"), Some(9)));
    }
    #[test]
    fn an_address_is_offered_once_with_who_it_is() {
        let users = json!({ "users": [{ "username": "pat", "name": "Pat", "email": "pat@example.com" }, { "username": "x", "name": "", "email": "x@user.control4.com" }] });
        let emails = json!({ "messages": [{ "name": "Leak", "to": "Pat@example.com,shop@example.com" }] });
        let house = json!({ "owner": [{ "key": "phone", "ovrc": "555" }, { "key": "email", "project": null, "ovrc": "owner@example.com" }] });
        let of = |now: &str| known_addresses(&users, &emails, &house, now).into_iter().map(|a| format!("{}: {}", a.0, a.1)).collect::<Vec<_>>();
        assert_eq!(of(""), ["owner@example.com: The customer, in OvrC", "pat@example.com: User Pat", "shop@example.com: In the email Leak"]);
        assert_eq!(of("PAT@example.com, owner@example.com"), ["shop@example.com: In the email Leak"]);
        assert!(known_addresses(&Value::Null, &Value::Null, &Value::Null, "").is_empty());
    }
    #[test]
    fn addresses_are_looked_at() {
        assert_eq!(addresses(" a@example.com; b@example.com ,").unwrap(), "a@example.com,b@example.com");
        assert_eq!(addresses("").unwrap(), "");
        for bad in ["someone", "a@b", "@example.com", "a b@example.com", "a@example.com x@y.z"] { assert!(addresses(bad).is_err(), "{bad}"); }
    }
}
