//! Push Notification and Email Notification: messages with a name, that scripts and buttons send.
use c4_area_agents::messages::{NO_ADDRESS, addresses};
use crate::parts::{aside, Side, Want, Words, copy, delete, options, small, typed_lines, value_of};
use crate::work::{Batch, Part, Plan, Then, Work, b, i, list, s};
use area::{Cx, Value, json};
use egui::Ui;
use kit::pickers::{Item, pick};
use kit::props::Kind;
use kit::{Icon, Prop, controls, pane, states};

#[derive(Default)]
pub struct Messages { side: Side, /** Name and address of the email that is being added. */ add: Option<(String, String)>, /** A variable that goes into the text as soon as the last change is there. */ put: Option<(i64, String)> }
/// The variables of a text with the names they are shown by: `${100001::108}` is `[Away]`. A second one with the same
/// name gets a number, so that each goes back to its own.
struct Codes(Vec<(String, String)>);
impl Codes {
    fn of(text: &str, name: &dyn Fn(i64, i64) -> Option<String>) -> Codes {
        let (mut all, mut rest): (Vec<(String, String)>, _) = (vec![], text);
        while let Some((_, after)) = rest.split_once("${") {
            let Some((id, then)) = after.split_once('}') else { rest = after; continue };
            let Some((d, v)) = id.split_once("::").and_then(|(d, v)| Some((d.trim().parse().ok()?, v.trim().parse().ok()?))) else { rest = after; continue };
            let code = format!("${{{id}}}");
            if !all.iter().any(|x| x.1 == code) {
                let n = name(d, v).unwrap_or_else(|| GONE.into());
                let free = |t: &String| !all.iter().any(|x| x.0 == *t);
                let label = std::iter::once(format!("[{n}]")).chain((2..).map(|k| format!("[{n} {k}]"))).find(free).unwrap_or_default();
                all.push((label, code));
            }
            rest = then;
        }
        Codes(all)
    }
    fn named(&self, text: &str) -> String { self.0.iter().fold(text.to_string(), |t, (label, code)| t.replace(code, label)) }
    fn coded(&self, text: &str) -> String { self.0.iter().fold(text.to_string(), |t, (label, code)| t.replace(label, code)) }
}
const GONE: &str = "a variable that is gone";

impl Messages {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, agent: i64, kind: &'static str) {
        if let Some(v) = work.take(Then::ShowRow) { self.side.made = Some(i(&v, "id")) }
        let push = kind == "push";
        let r = cx.ops.read::<Value>("agents", "messages", json!({ "kind": kind }));
        let fresh = !r.busy && !work.any();
        let Some(all) = r.show(ui, cx.ops, "Reading the messages...") else { return };
        let rows = list(&all, "messages");
        let [left, main] = Side::panes(ui, "agents.messages");
        let (icon, one) = if push { (Icon::Notification, "push notification") } else { (Icon::Email, "email") };
        let w = Words { icon, one, second: "", copies: true, own: &[] };
        let mut want = pane(ui, left, |ui| self.side.left(ui, cx, &w, agent, rows, |_| "".into(), |_| true));
        pane(ui, main, |ui| match self.side.one(rows) {
            None => states::empty(ui, icon, if push { "No push notifications yet" } else { "No emails yet" }, if push { "A push notification goes to the phones of the people who live here, when a script or a button sends it." } else { "An email goes to the addresses you give it, when a script sends it." }),
            Some(m) => { let t = self.side.title(ui, cx, agent, m); if t != Want::Nothing { want = t } self.form(ui, cx, work, &all, m, kind, fresh) }
        });
        match want {
            Want::Add if !push => self.add = Some(Default::default()),
            Want::Add => work.name("Add a push notification", "", "Add", "name", Plan::new("message_save", json!({ "kind": kind }), "Added {}").then(Then::ShowRow)),
            Want::Copy(id) => copy(work, rows, id, "message_save", json!({ "kind": kind }), 100),
            Want::Delete(id) => if let Some(m) = rows.iter().find(|m| i(m, "id") == id) { delete(work, agent, m, "The message goes, with the script lines that send it.", "message_remove", json!({ "kind": kind, "id": id })) },
            Want::Nothing => {}
        }
        self.adding(cx, work);
    }
    /// An email is made with its address: the controller keeps no subject and no text without one.
    fn adding(&mut self, cx: &mut Cx, work: &mut Work) {
        let Some((mut name, mut to)) = self.add.take() else { return };
        let bad = match addresses(&to) { Ok(t) if t.is_empty() => "Give it an address".to_string(), Ok(_) => String::new(), Err(e) => e.message };
        let why = if name.trim().is_empty() { "Give it a name".to_string() } else { bad };
        let (mut add, mut close) = (false, false);
        let open = crate::parts::window(cx.ctx, "Add an email", 460.0, |ui| {
            controls::row(ui, "Name", |ui| { let r = controls::field(ui, &mut name, "", 280.0); controls::start_here(controls::named(r, "Name")) });
            controls::row(ui, "To", |ui| { let r = controls::field(ui, &mut to, "name@example.com", 280.0); controls::named(r, "To") });
            if let Some(a) = known(ui, cx, &to) { to = joined(&to, &a) }
            controls::hint(ui, "Several addresses with commas between them.");
        }, |ui, enter| {
            add = controls::button_with(ui, Icon::Add, "Add", controls::Tone::Primary, why.is_empty(), &why).clicked() || enter && why.is_empty();
            close = controls::button(ui, Icon::Close, "Cancel").clicked();
            crate::parts::why(ui, &why);
        });
        if add { work.go(cx, Plan::new("message_save", json!({ "kind": "email", "name": name.trim(), "to": to.trim() }), format!("Added {}", name.trim())).then(Then::ShowRow)) } else if open && !close { self.add = Some((name, to)) }
    }

    fn form(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, m: &Value, kind: &'static str, fresh: bool) {
        let (id, name, push) = (i(m, "id"), s(m, "name"), kind == "push");
        let save = |k: &str, v: Value| { let mut p = json!({ "kind": kind, "id": id }); p[k] = v; Plan::new("message_save", p, format!("{name} saved")) };
        controls::toolbar(ui, |ui| {
            let why = if !push && s(m, "to").is_empty() { "It has no address yet" } else if s(m, "text").is_empty() && s(m, "subject").is_empty() { "It is empty" } else { "" };
            if controls::button_with(ui, Icon::Play, if push { "Send Push Notification" } else { "Send Email" }, controls::Tone::Normal, why.is_empty(), why).on_hover_text("Asks first, then really sends it").clicked() {
                work.really(format!("Send \"{name}\" now?"), if push { "It goes to the phones of the people who live here.".to_string() } else { format!("It goes to {}.", s(m, "to")) }, "Send", Plan::new("message_send", json!({ "kind": kind, "id": id }), format!("{name} is on its way")).noted());
            }
            if work.busy("message_save") { states::busy(ui) }
        });
        can_send(ui, cx);
        let vars = cx.ops.read::<Value>("agents", "variables", json!({ "system": true })).value;
        let vars = vars.as_deref().map(|v| list(v, "variables")).unwrap_or(&[]);
        let named = |d: i64, v: i64| vars.iter().find(|x| i(x, "device_id") == d && i(x, "variable_id") == v).map(|x| if d == 100_001 { s(x, "name").to_string() } else { format!("{} {}", s(x, "owner"), s(x, "name")) });
        // The boxes show the name of a variable, never its number.
        let codes = Codes::of(&format!("{}\n{}", s(m, "subject"), s(m, "text")), &named);
        let mut p = vec![Prop::new("name", "Name", name, Kind::Text)];
        if !push { p.push(Prop { help: "Several addresses with commas between them".into(), ..Prop::new("to", "To", s(m, "to"), Kind::Text) }) }
        // Without an address the controller keeps nothing else: the rest comes when there is one.
        let homeless = !push && s(m, "to").is_empty();
        if homeless { p[1].says = NO_ADDRESS.into() } else { p.push(Prop::new("subject", "Subject", codes.named(s(m, "subject")), Kind::Text)) }
        self.side.refused.mark(&mut p);
        // Without the internet the controller has no names for them: the numbers stay, and one line says why.
        let mut nameless = vec![];
        if push {
            for (k, all_of, t) in [("category", "categories", "Category"), ("severity", "severities", "Severity")] {
                let now = i(m, k).to_string();
                let mut o: Vec<(String, String)> = list(all, all_of).iter().map(|x| (i(x, "id").to_string(), s(x, "name").to_string())).collect();
                if o.is_empty() { nameless.insert(0, (t, i(m, k))); continue }
                if !o.iter().any(|x| x.0 == now) { o.insert(0, (now.clone(), "None".into())) }
                p.push(Prop::new(k, t, now, options(o)));
            }
        }
        kit::scroll(ui, "message", |ui| controls::padded(ui, |ui| {
            if let Some(c) = self.side.grid.show(ui, "message", &p) {
                self.side.refused.clear();
                // A wrong address stays in the field, with what is wrong with it.
                let bad = if c.key != "to" { None } else { match addresses(&c.value) { Ok(t) if t.is_empty() && !homeless => Some(NO_ADDRESS.to_string()), Ok(_) => None, Err(e) => Some(e.message) } };
                if let Some(why) = bad { return self.side.refused.set(&c, why) }
                work.go(cx, save(&c.key, if matches!(c.key.as_str(), "category" | "severity") { json!(c.value.parse::<i64>().unwrap_or(0)) } else if c.key == "subject" { json!(codes.coded(&c.value)) } else { value_of(&p, &c) }));
            }
            if !push && let Some(a) = known(ui, cx, s(m, "to")) { work.go(cx, save("to", json!(joined(s(m, "to"), &a)))) }
            if homeless { return }
            if !nameless.is_empty() { ui.add_space(6.0); small(ui, &stay(&nameless)); if push && list(m, "attachments").is_empty() && list(all, "attachable").is_empty() { small(ui, "Attachments: nothing in this project offers a picture for a message.") } }
            ui.add_space(10.0);
            controls::heading(ui, if push { "Message" } else { "Body" });
            if let Some(t) = typed_lines(ui, if push { "Message text" } else { "Body" }, &codes.named(s(m, "text")), "What it says", if push { 4 } else { 8 }) { work.go(cx, save("text", json!(codes.coded(&t)))) }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                // The project's own variables stand first.
                let mut find: Vec<&Value> = vars.iter().filter(|v| !s(v, "name").is_empty()).collect();
                find.sort_by_key(|v| !b(v, "custom"));
                let items: Vec<Item> = find.iter().enumerate().map(|(n, v)| Item::new(n as i64, s(v, "name"), s(v, "owner"), Icon::Variable)).collect();
                let mut one = None;
                if pick(ui, "Add a variable", &mut one, &items, "Add a variable", 230.0) && let Some(v) = one.and_then(|n| find.get(n as usize)) { self.put = Some((id, format!("${{{}::{}}}", i(v, "device_id"), i(v, "variable_id")))) }
                aside(ui, "Its value at that moment goes into the text.");
            });
            // Typing is saved when the field is left, so the text is first read back.
            if let Some((to, var)) = self.put.take() {
                if to != id {} else if fresh && !work.any() { let t = s(m, "text"); work.go(cx, save("text", json!(format!("{t}{}{var}", if t.is_empty() || t.ends_with(char::is_whitespace) { "" } else { " " })))) } else { self.put = Some((to, var)); cx.ctx.request_repaint() }
            }
            if !vars.is_empty() && codes.0.iter().any(|x| x.0.contains(GONE)) { ui.add_space(8.0); states::note(ui, Icon::Warning, "A variable in this text is not in the project any more. Take it out of the text, or put another one in."); }
            if push { self.attached(ui, cx, work, all, m, &save) }
            else { copies(ui, cx, work, all, m) }
            self.side.does(ui, cx, m, &[], "No script sends this yet.");
        }));
    }
    fn attached(&mut self, ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, m: &Value, save: &dyn Fn(&str, Value) -> Plan) {
        let (now, can) = (list(m, "attachments"), list(all, "attachable"));
        // Nothing attached and nothing that could be: no empty block.
        if now.is_empty() && can.is_empty() { return }
        let name = |a: &Value| can.iter().find(|c| c["owner"] == a["owner"] && c["id"] == a["id"]).map(|c| s(c, "name").to_string()).unwrap_or_else(|| "Something the project does not have any more".into());
        ui.add_space(12.0);
        controls::heading(ui, "Attachments");
        for (n, a) in now.iter().enumerate() {
            ui.push_id(n, |ui| ui.horizontal(|ui| {
                Icon::Image.show(ui);
                ui.label(name(a));
                if controls::icon_button(ui, Icon::Close, &format!("Take {} out", name(a))).clicked() { let rest: Vec<&Value> = now.iter().enumerate().filter(|x| x.0 != n).map(|x| x.1).collect(); work.go(cx, save("attachments", json!(rest))) }
            }));
        }
        let left: Vec<(usize, &Value)> = can.iter().enumerate().filter(|(_, c)| !now.iter().any(|a| a["owner"] == c["owner"] && a["id"] == c["id"])).collect();
        let items: Vec<Item> = left.iter().map(|(n, c)| Item::new(*n as i64, s(c, "name"), "", Icon::Image)).collect();
        let mut one = None;
        if !items.is_empty() && pick(ui, "Add a picture", &mut one, &items, "Add a picture", 262.0) && let Some(c) = one.and_then(|n| can.get(n as usize)) {
            let mut new: Vec<Value> = now.to_vec();
            new.push(json!({ "owner": c["owner"], "id": c["id"] }));
            work.go(cx, save("attachments", json!(new)));
        }
    }
}

/// What the program knows about sending: that the controller is not registered, does not reach Control4, or which license it
/// has. As long as nobody knows, what it needs.
fn can_send(ui: &mut Ui, cx: &mut Cx) {
    let account = crate::small::account(cx);
    let license = cx.ops.read::<Value>("agents", "backup", json!({})).value.map(|b| s(&b, "license").to_string()).unwrap_or_default();
    let (text, to) = sending(account.as_deref().unwrap_or(&Value::Null), &license);
    controls::padded(ui, |ui| if to { states::note(ui, Icon::Warning, &text); crate::small::to_account(ui, cx) } else { small(ui, &text) });
}
/// The words, and whether Account Services is where it goes on.
fn sending(account: &Value, license: &str) -> (String, bool) {
    if s(account, "registered") == "no" { return ("This controller is not registered with Control4, so nothing can be sent.".into(), true) }
    if s(account, "servers") == "no" { return ("The controller does not reach the servers of Control4 now, so nothing can be sent. Look at its internet connection.".into(), true) }
    let ready = s(account, "registered") == "yes" && s(account, "servers") == "yes";
    let needs = "a Control4 account with 4Sight or Connect";
    match (ready, license) {
        (true, "" | "license_unknown") => (format!("The controller is registered and online. Sending also needs {needs}; it does not say whether this one has it."), false),
        (true, l) => (format!("The controller is registered and online. Its license: {l}."), false),
        _ => (format!("Sending needs the internet and {needs}."), false),
    }
}
/// The addresses that are known already, one to take.
fn known(ui: &mut Ui, cx: &Cx, now: &str) -> Option<String> {
    let get = |area: &str, op: &str, a: Value| if cx.ops.has(area) { cx.ops.read::<Value>(area, op, a).value } else { None };
    let (users, emails, house) = (get("agents", "users", json!({})), get("agents", "messages", json!({ "kind": "email" })), get("ovrc", "house", json!({})));
    let none = Value::Null;
    let all = c4_area_agents::messages::known_addresses(users.as_deref().unwrap_or(&none), emails.as_deref().unwrap_or(&none), house.as_deref().unwrap_or(&none), now);
    if all.is_empty() { return None }
    let items: Vec<Item> = all.iter().enumerate().map(|(n, (a, who))| Item::new(n as i64, a, who, Icon::Email)).collect();
    let mut one = None;
    pick(ui, "Add a known address", &mut one, &items, "Add a known address", 262.0).then(|| one.and_then(|n| all.get(n as usize)).map(|a| a.0.clone())).flatten()
}
fn joined(now: &str, new: &str) -> String { let now = now.trim().trim_end_matches([',', ';']); if now.is_empty() { new.into() } else { format!("{now},{new}") } }
/// The script lines that send this email keep a copy of its text: those that have an old one, and the button that gives them the new one.
fn copies(ui: &mut Ui, cx: &mut Cx, work: &mut Work, all: &Value, m: &Value) {
    let agent = i(all, "agent_id");
    let (id, name) = (i(m, "id"), s(m, "name"));
    let uses = cx.ops.read::<Value>("agents", "uses", json!({ "agent": agent, "id": id })).value;
    let lines = uses.iter().flat_map(|u| list(u, "lines")).filter(|l| l["step"].is_i64()).collect::<Vec<_>>();
    if lines.is_empty() || uses.as_ref().is_none_or(|u| u["lines_stay"] != true) { return }
    ui.add_space(10.0);
    let n = crate::work::count(lines.len(), "script line", "script lines");
    states::note(ui, Icon::Info, &format!("{n} that {} this email {} a copy of the text. After a change here, update {} too, or the old text goes out.", if lines.len() == 1 { "sends" } else { "send" }, if lines.len() == 1 { "keeps" } else { "keep" }, if lines.len() == 1 { "it" } else { "them" }));
    let yes = if lines.len() == 1 { "Update this line".to_string() } else { format!("Update these {} lines", lines.len()) };
    if controls::button_with(ui, Icon::Refresh, &yes, controls::Tone::Primary, !work.any(), "Something is being saved").on_hover_text("They send the email as it is here now. One step in Undo").clicked() {
        let parts = lines.iter().map(|l| Part { name: s(l, "on").into(), op: "update_step", args: json!({ "device": l["device"], "event": l["event"], "step": l["step"], "action": { "device": agent, "key": "email.send", "values": { "email": id.to_string() } } }), back: vec![] }).collect();
        let mut b = Batch::new(parts, format!("{n} {} {name} as it is now", if lines.len() == 1 { "sends" } else { "send" }));
        (b.area, b.words) = ("programming", ("script line", "script lines"));
        work.all(cx, b);
    }
}
/// The line for a category and a severity that have no names to choose from.
fn stay(of: &[(&str, i64)]) -> String {
    let all: Vec<String> = of.iter().map(|(t, n)| if *n == 0 { format!("no {t}") } else { format!("{t} {n}") }).collect();
    let mut text = all.join(" and ");
    if text.starts_with("no ") { text.replace_range(..1, "N") }
    format!("{text} {} as {}. Their names come from the internet; with it they can be chosen.", if of.len() == 1 { "stays" } else { "stay" }, if of.len() == 1 { "it is" } else { "they are" })
}

#[cfg(test)]
mod tests {
    #[test]
    fn sending_says_what_the_program_knows() {
        let of = |r: &str, s: &str, l: &str| super::sending(&area::json!({ "registered": r, "servers": s }), l);
        assert!(of("no", "unknown", "").0.contains("not registered") && of("no", "yes", "").1);
        assert!(of("yes", "no", "").0.contains("does not reach") && of("yes", "no", "").1);
        assert_eq!(of("yes", "yes", "4Sight"), ("The controller is registered and online. Its license: 4Sight.".into(), false));
        assert!(super::sending(&area::Value::Null, "4Sight").0.starts_with("Sending needs"));
        assert_eq!((super::joined("", "a@b.c"), super::joined("x@y.z, ", "a@b.c")), ("a@b.c".into(), "x@y.z,a@b.c".into()));
    }
    #[test]
    fn numbers_without_names_are_told_in_one_line() {
        assert_eq!(super::stay(&[("Severity", 4), ("Category", 1)]), "Severity 4 and Category 1 stay as they are. Their names come from the internet; with it they can be chosen.");
        assert_eq!(super::stay(&[("Severity", 0), ("Category", 0)]), "No Severity and no Category stay as they are. Their names come from the internet; with it they can be chosen.");
    }
    #[test]
    fn variables_read_as_their_name() {
        let name = |d: i64, v: i64| (d == 100_001 && v == 108).then(|| "Away".to_string());
        let both = |t: &str| { let c = super::Codes::of(t, &name); let shown = c.named(t); assert_eq!(c.coded(&shown), t, "it goes back as it was"); shown };
        assert_eq!(both("The house is ${100001::108}."), "The house is [Away].");
        assert_eq!(both("a ${1::2} b ${1::3}"), "a [a variable that is gone] b [a variable that is gone 2]");
        assert_eq!(both("costs ${5 and ${x} more [Away]"), "costs ${5 and ${x} more [Away]");
        // What is typed around it stays, also words in brackets that are no variable.
        assert_eq!(super::Codes::of("${100001::108}", &name).coded("Now [Away] [sic]"), "Now ${100001::108} [sic]");
    }
}
