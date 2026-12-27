//! Guest Services: what a guest can ask for on the touch screen, and buttons of the project in the same menu.
//!
//! Tried on 4.3.0 and 3.4.2: every write answers nothing and says so in a notice (`service_added`,
//! `service_changed`, `service_removed`, `services_reordered`). Names twice are taken, so they are checked here.

use crate::extra::{ask, changed, find, lost, named, send};
use crate::state::Names;
use c4_ctx::c4_core::xml::{esc, Element};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Value};

/// Composer's pictures, by number.
pub const PICTURES: &[&str] = &["Housekeeping", "Bellman", "Linens", "Valet", "Turndown", "Rollaway", "Privacy", "Service Room"];
#[derive(Debug, Clone, PartialEq)]
struct Service { id: i64, name: String, about: String, picture: i64, reset: i64, opera: String, button: Option<i64> }
impl Service {
    fn read(e: &Element) -> Option<Service> {
        let (w, n) = (|k: &str| e.attr(k).unwrap_or("").trim().to_string(), |k: &str| e.attr(k).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0));
        let button = match e.name.as_str() { "guest_service" => None, "shortcut" => Some(n("shortcut_id")), _ => return None };
        Some(Service { id: n("id"), name: w("name"), about: w("description"), picture: n("icon"), reset: n("delay"), opera: w("operarequest"), button })
    }
    fn json(&self, names: &Names) -> Value {
        json!({ "id": self.id, "name": match self.button { Some(b) => names.label(b), None => self.name.clone() }, "about": self.about, "picture": self.picture, "reset_minutes": self.reset, "opera_request": self.opera, "button_id": self.button })
    }
}
async fn agent(ctx: &Ctx) -> AreaResult<i64> { find(ctx, "agent_services", "Guest Services").await }
async fn all(ctx: &Ctx, agent: i64) -> AreaResult<Vec<Service>> {
    let r = send(ctx, agent, "GET_ALL_SERVICES", &[]).await?;
    let list = r.iter("guest_services").flat_map(|g| g.children.iter()).filter_map(Service::read).collect();
    Ok(list)
}
pub async fn list(ctx: &Ctx) -> AreaResult {
    let agent = agent(ctx).await?;
    let names = Names::load(ctx).await?;
    let rows: Vec<Value> = all(ctx, agent).await?.iter().map(|s| s.json(&names)).collect();
    let items = ctx.items().await?;
    let buttons: Vec<Value> = items.of_type(c4_ctx::c4_core::item_type::PROXY).iter().filter(|n| crate::state::driver_base(n.driver_file.as_deref().unwrap_or("")) == "uibutton").map(|n| json!({ "id": n.id, "name": names.label(n.id) })).collect();
    Ok(json!({ "agent_id": agent, "services": rows, "pictures": PICTURES, "buttons": buttons }))
}
/// `service_save`: without `id` a new one; `button_id` puts a button of the project into the menu.
pub async fn save(ctx: &Ctx, args: &Args) -> AreaResult {
    let agent = agent(ctx).await?;
    let names = Names::load(ctx).await?;
    let there = all(ctx, agent).await?;
    let old = match args.opt_i64("id")? { Some(i) => Some(there.iter().find(|s| s.id == i).cloned().ok_or_else(|| AreaError::not_found(format!("There is no guest service {i}.")))?), None => None };
    if let (None, Some(b)) = (&old, args.opt_i64("button_id")?) {
        if names.name(b).is_none() { return Err(AreaError::not_found(format!("There is no button {b}."))) }
        if there.iter().any(|s| s.button == Some(b)) { return Err(AreaError::conflict("That button is already in the menu.")) }
        ask(ctx, agent, "ADD_SERVICE", &[("type", "shortcut"), ("shortcut_id", &b.to_string())], &["service_added"]).await?;
        changed(ctx);
        let new = all(ctx, agent).await?.into_iter().find(|s| s.button == Some(b)).ok_or_else(|| lost("the button is not in the menu"))?;
        let mut v = new.json(&names);
        v["undo"] = json!([{ "op": "service_remove", "args": { "id": new.id } }]);
        return Ok(v);
    }
    let mut s = old.clone().unwrap_or(Service { id: 0, name: String::new(), about: String::new(), picture: 0, reset: 1, opera: String::new(), button: None });
    if s.button.is_some() { return Err(AreaError::conflict("This is a button of the project. Change it where it stands in its room.")) }
    if old.is_none() || args.has("name") { s.name = named(args, "A service")?.to_string(); }
    if there.iter().any(|o| o.id != s.id && o.button.is_none() && o.name.eq_ignore_ascii_case(&s.name)) { return Err(AreaError::conflict(format!("There is already a service called \"{}\".", s.name))) }
    if let Some(a) = args.opt_str("about")? { s.about = a.trim().to_string(); }
    if let Some(o) = args.opt_str("opera_request")? { s.opera = o.trim().to_string(); }
    if let Some(n) = args.opt_i64("picture")? { if !(0..PICTURES.len() as i64).contains(&n) { return Err(AreaError::bad_request(format!("picture goes from 0 to {}: {}.", PICTURES.len() - 1, PICTURES.join(", ")))) } s.picture = n; }
    // 0: it stays asked for until somebody cancels it. Composer's box goes to a day.
    if let Some(n) = args.opt_i64("reset_minutes")? { if !(0..=1440).contains(&n) { return Err(AreaError::bad_request("reset_minutes goes from 0 to 1440.")) } s.reset = n; }
    let xml = |s: &Service| format!("<guest_service id=\"{}\" name=\"{}\" description=\"{}\" delay=\"{}\" operarequest=\"{}\" icon=\"{}\"/>", s.id, esc(&s.name), esc(&s.about), s.reset, esc(&s.opera), s.picture);
    if old.is_none() {
        let (_, n) = ask(ctx, agent, "ADD_SERVICE", &[("name", &s.name), ("description", &s.about), ("icon", &s.picture.to_string()), ("delay", &s.reset.to_string()), ("operarequest", &s.opera)], &["service_added"]).await?;
        s.id = n.and_then(|n| n.child("guest_service").and_then(|g| g.attr("id")).and_then(|v| v.trim().parse().ok())).unwrap_or(0);
        if s.id == 0 { s.id = all(ctx, agent).await?.iter().find(|x| x.name == s.name && !there.iter().any(|t| t.id == x.id)).map(|x| x.id).ok_or_else(|| lost("the service is not in the list"))?; }
    }
    // The agent of a new service forgets the Opera request, so it is written the way a change is.
    if old.is_some() || !s.opera.is_empty() { ask(ctx, agent, "EDIT_SERVICE", &[("guest_service", &xml(&s))], &["service_changed"]).await?; }
    changed(ctx);
    let kept = all(ctx, agent).await?.into_iter().find(|k| k.id == s.id).ok_or_else(|| lost("the service is not in the list"))?;
    if kept != s { return Err(lost("the service was kept differently").with_detail(kept.json(&names))) }
    let mut v = kept.json(&names);
    let mut before = old.as_ref().map(|o| o.json(&names));
    if let Some(b) = &mut before { b.as_object_mut().unwrap().remove("button_id"); }
    v["undo"] = match before { None => json!([{ "op": "service_remove", "args": { "id": s.id } }]), Some(b) => json!([{ "op": "service_save", "args": b }]) };
    Ok(v)
}
pub async fn remove(ctx: &Ctx, args: &Args) -> AreaResult {
    let id = args.i64("id")?;
    let agent = agent(ctx).await?;
    let there = all(ctx, agent).await?;
    let old = there.iter().find(|s| s.id == id).ok_or_else(|| AreaError::not_found(format!("There is no guest service {id}.")))?;
    let mut make = old.json(&Names::load(ctx).await?);
    let name = make["name"].as_str().unwrap_or("").to_string();
    make.as_object_mut().unwrap().remove("id");
    make["order"] = json!(there.iter().map(|s| s.id).collect::<Vec<_>>());
    let kept = crate::back::keep(ctx, "service", agent, id, &name, make, vec![]).await;
    ask(ctx, agent, "REMOVE_SERVICE", &[("id", &id.to_string())], &["service_removed"]).await?;
    changed(ctx);
    if all(ctx, agent).await?.iter().any(|s| s.id == id) { return Err(lost("the service is still there")) }
    Ok(kept.answer(ctx, json!({ "id": id, "removed": true })).await)
}
/// A service that was made again (`was`, now `is`) stands where it stood in the menu; what is new since comes last.
pub(crate) async fn stand(ctx: &Ctx, order: &Value, was: i64, is: i64) -> AreaResult<()> {
    let now: Vec<i64> = all(ctx, agent(ctx).await?).await?.iter().map(|s| s.id).collect();
    let mut want: Vec<i64> = Vec::new();
    for n in order.as_array().into_iter().flatten().filter_map(Value::as_i64).map(|n| if n == was { is } else { n }) { if now.contains(&n) && !want.contains(&n) { want.push(n) } }
    let more: Vec<i64> = now.iter().copied().filter(|n| !want.contains(n)).collect();
    want.extend(more);
    if want != now { self::order(ctx, &Args::new(json!({ "ids": want }))).await?; }
    Ok(())
}
/// `service_order`: the whole menu, in the order guests see it.
pub async fn order(ctx: &Ctx, args: &Args) -> AreaResult {
    let ids: Vec<i64> = args.value("ids")?.as_array().map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
    let agent = agent(ctx).await?;
    let was: Vec<i64> = all(ctx, agent).await?.iter().map(|s| s.id).collect();
    let (mut a, mut b) = (ids.clone(), was.clone()); a.sort_unstable(); b.sort_unstable();
    if a != b { return Err(AreaError::bad_request("ids has to name every service once.")) }
    let word = |l: &[i64]| l.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    if ids != was { ask(ctx, agent, "REORDER_SERVICES", &[("order", &word(&ids))], &["services_reordered"]).await?; }
    changed(ctx);
    if all(ctx, agent).await?.iter().map(|s| s.id).collect::<Vec<_>>() != ids { return Err(lost("the order is still the old one")) }
    Ok(json!({ "ids": ids, "unchanged": ids == was, "undo": if ids == was { json!([]) } else { json!([{ "op": "service_order", "args": { "ids": was } }]) } }))
}
