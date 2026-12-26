//! The project root: what Composer shows on its Project Settings, Information, Lighting
//! Defaults and Allowed Networks tabs, and the writes behind them.

use c4_ctx::c4_core::item_type as t;
use c4_ctx::c4_core::xml::Element;
use c4_ctx::c4_core::Response;
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, Items, Value};

use crate::write::back;
use crate::{model, setup, KEY};

/// Project settings kept in the root item's `<itemdata>` that have no call of their own.
/// (key, kind): `bool` is `True`/`False`, `color` six hex digits, `scale` the temperature
/// scale, `text` anything, `finish`, `align` and `size` a number with a name.
///
/// The allowed networks (`cidr_rules`) can lock this program out of the controller, so they ask
/// first and are checked as Composer checks them ([`networks`]).
///
/// The owner, the dealer and the notes (`project_info`) are in [`crate::info`].
const DATA_FIELDS: &[(&str, &str)] = &[
    ("use_24hour_clock", "bool"),
    ("push_settings", "bool"),
    ("cidr_rules", "networks"),
    ("scale", "scale"),
    ("city_name", "text"),
    ("top_on", "color"),
    ("top_off", "color"),
    ("bottom_on", "color"),
    ("bottom_off", "color"),
    ("toggle_on", "color"),
    ("toggle_off", "color"),
    ("backlight", "color"),
    ("nominal_voltage", "volts"),
    ("din_rail_c4_panel", "bool"),
    ("din_rail_arc_fault", "bool"),
    ("keycap_finish", "finish"),
    ("text_alignment", "align"),
    ("text_size", "size"),
    ("lux_keycap_finish", "finish"),
    ("lux_text_alignment", "align"),
    ("lux_text_size", "lux size"),
];
/// What stands on its own in the project's settings. All the rest (voltage, DIN rail, colors,
/// engraving) is one block: the controller sets every part of it that is left out to nothing,
/// the mains voltage to 0 (seen on 3.4.2). So that block is always sent whole.
const ALONE: &[&str] = &[
    "uuid", "project_version", "zipcode", "latitude", "longitude", "timezone", "city_name", "country_code", "country_name", "cidr_rules",
    "use_24hour_clock", "push_settings", "sslonly", "scale", "custom_colors", "geo", "project_info",
];
/// Countries by code, with the name that goes with it.
const COUNTRIES: &str = "US United States|CA Canada|MX Mexico|GB United Kingdom|IE Ireland|AU Australia|NZ New Zealand|AT Austria|BE Belgium|BG Bulgaria|HR Croatia|CY Cyprus|CZ Czech Republic|DK Denmark|EE Estonia|FI Finland|FR France|DE Germany|GR Greece|HU Hungary|IS Iceland|IT Italy|LV Latvia|LT Lithuania|LU Luxembourg|MT Malta|NL Netherlands|NO Norway|PL Poland|PT Portugal|RO Romania|RS Serbia|SK Slovakia|SI Slovenia|ES Spain|SE Sweden|CH Switzerland|TR Turkey|UA Ukraine|AR Argentina|BR Brazil|CL Chile|CO Colombia|CR Costa Rica|DO Dominican Republic|EC Ecuador|GT Guatemala|JM Jamaica|PA Panama|PE Peru|PR Puerto Rico|UY Uruguay|BH Bahrain|EG Egypt|IL Israel|JO Jordan|KW Kuwait|LB Lebanon|MA Morocco|OM Oman|QA Qatar|SA Saudi Arabia|ZA South Africa|AE United Arab Emirates|CN China|HK Hong Kong|IN India|ID Indonesia|JP Japan|KR Korea|MY Malaysia|PK Pakistan|PH Philippines|SG Singapore|LK Sri Lanka|TW Taiwan|TH Thailand|VN Vietnam";
fn countries() -> impl Iterator<Item = (&'static str, &'static str)> {
    COUNTRIES.split('|').filter_map(|c| c.split_once(' '))
}
/// The numbers that have names.
fn named(kind: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match kind {
        "finish" => Some(setup::FINISH),
        "align" => Some(setup::ALIGNMENT),
        // 4.3.0 takes nothing but its own two sizes for the Lux keypads.
        "size" => Some(&setup::TEXT_SIZE[..4]),
        "lux size" => Some(&setup::TEXT_SIZE[4..]),
        _ => None,
    }
}
/// An IPv4 network as `address/bits`: its first address and how many bits count.
fn network(rule: &str) -> Option<(u32, u32)> {
    let (address, bits) = rule.trim().split_once('/')?;
    let (address, bits) = (address.trim().parse::<std::net::Ipv4Addr>().ok()?, bits.trim().parse::<u32>().ok().filter(|b| *b <= 32)?);
    let mask = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
    Some((u32::from(address) & mask, bits))
}
fn holds(rule: (u32, u32), address: u32) -> bool {
    let mask = if rule.1 == 0 { 0 } else { u32::MAX << (32 - rule.1) };
    address & mask == rule.0
}
/// The allowed networks as the controller keeps them: one `address/bits` each, sorted, with `:`
/// between them. Lines, commas, spaces or colons may stand between them in what is typed. The rules
/// are Composer's own: no `/0`, and nothing that takes in 172.18.0.1 to 172.18.0.255, which the
/// controller uses inside itself. `reached_at`: the address this program reaches the controller at;
/// a list without it would lock this program out.
pub(crate) fn networks(typed: &str, reached_at: Option<std::net::Ipv4Addr>) -> AreaResult<String> {
    let mut all: Vec<String> = Vec::new();
    let mut rules = Vec::new();
    for rule in typed.split(|c: char| c == ':' || c == ',' || c == ';' || c.is_whitespace()).map(str::trim).filter(|r| !r.is_empty()) {
        let Some(n) = network(rule) else {
            return Err(AreaError::bad_request(format!("\"{rule}\" is not a network. Write an address, a slash and the number of bits, for example 192.168.1.0/24.")));
        };
        if n.1 == 0 {
            return Err(AreaError::bad_request("A network with /0 is every network, and the controller does not take that. Leave the list empty for no limit."));
        }
        let own = (u32::from(std::net::Ipv4Addr::new(172, 18, 0, 1)), u32::from(std::net::Ipv4Addr::new(172, 18, 0, 255)));
        if holds(n, own.0) || holds(n, own.1) || (n.0 >= own.0 && n.0 <= own.1) {
            return Err(AreaError::bad_request(format!("\"{rule}\" takes in 172.18.0.1 to 172.18.0.255, which the controller uses inside itself. Make it smaller.")));
        }
        if !all.iter().any(|a| a == rule) {
            all.push(rule.to_string());
            rules.push(n);
        }
    }
    if let (Some(at), false) = (reached_at, rules.is_empty()) {
        if !rules.iter().any(|r| holds(*r, u32::from(at))) {
            return Err(AreaError::bad_request(format!("Nothing was changed. This program reaches the controller at {at}, and that is in none of these networks: it would lock itself out. Add the network {at} is in.")));
        }
    }
    all.sort();
    Ok(all.join(":"))
}

/// The mains voltages Composer offers for centralized lighting.
const VOLTS: [&str; 9] = ["100", "110", "115", "120", "127", "220", "230", "240", "277"];

fn root_of(items: &Items) -> AreaResult<(i64, String)> {
    items
        .of_type(t::PROJECT)
        .first()
        .map(|p| (p.id, p.name.clone()))
        .ok_or_else(|| AreaError::internal("The project has no root item."))
}

fn scalar(r: &Response, tag: &str) -> String {
    match r.root.find_text(tag).or_else(|| r.root.iter(tag).next().map(|e| e.text.as_str())) {
        Some(v) => v.trim().to_string(),
        None => r.text().to_string(),
    }
}

fn data_json(data: Option<&Element>) -> Value {
    let mut out = serde_json::Map::new();
    if let Some(data) = data {
        for c in &data.children {
            if model::is_secret_name(&c.name) {
                continue;
            }
            let v = if c.children.is_empty() { Value::String(c.text.trim().to_string()) } else { c.to_json() };
            out.insert(c.name.clone(), v);
        }
    }
    Value::Object(out)
}

/// `project`: the project root and its settings.
pub async fn project(ctx: &Ctx) -> AreaResult {
    let items = crate::items(ctx).await?;
    let (id, name) = root_of(&items)?;
    let element = items.element(id);
    let data = element.and_then(|e| e.child("itemdata"));
    let version = element.map(|e| {
        ["majorversion", "minorversion", "buildnumber"]
            .iter()
            .filter_map(|a| e.attr(a))
            .collect::<Vec<_>>()
            .join(".")
    });
    // The locale is the one setting that is not in the item data.
    let d = crate::director(ctx).await?;
    let locale = match d.get_locale().await {
        Ok(r) if r.fault().is_none() => json!({
            "locale": scalar(&r, "locale"),
            "secondary_locale": r.root.iter("secondary_locale").next().map(|e| e.text.trim().to_string()).unwrap_or_default(),
            "encoding": r.root.iter("encoding").next().map(|e| e.text.trim().to_string()).unwrap_or_default(),
        }),
        _ => Value::Null,
    };
    // Date and time come through the controller's System Manager; a virtual controller
    // answers nothing, which is shown as "not reported".
    let clock = |r: c4_ctx::c4_core::Result<Response>| match r {
        Ok(r) if r.fault().is_none() => {
            let v = r.root.text_content().trim().to_string();
            if v.is_empty() { Value::Null } else { Value::String(v) }
        }
        _ => Value::Null,
    };
    let date = clock(d.get_date().await);
    let time = clock(d.get_time().await);
    let all = items.all();
    Ok(json!({
        "id": id,
        "name": name,
        "director_version": version,
        "created": element.and_then(|e| e.child_text("created_datetime")).unwrap_or("").trim(),
        "data": data_json(data),
        "information": crate::info::information(data),
        "locale": locale,
        "date": date,
        "time": time,
        "editable": DATA_FIELDS.iter().map(|f| f.0).collect::<Vec<_>>(),
        "choices": choices(data),
        "counts": {
            "items": items.len(),
            "rooms": all.iter().filter(|n| n.item_type == t::ROOM).count(),
            "devices": all.iter().filter(|n| n.item_type == t::DRIVER).count(),
            "agents": all.iter().filter(|n| n.item_type == t::AGENT).count(),
        },
    }))
}

fn confirm(field: &str, want: &str, got: &str) -> AreaResult {
    let same = got == want
        || matches!((want.parse::<f64>(), got.parse::<f64>()), (Ok(a), Ok(b)) if (a - b).abs() < 1e-6);
    if same {
        Ok(json!({ "field": field, "value": got }))
    } else {
        Err(AreaError::not_confirmed(format!(
            "The controller accepted the change but still reports \"{got}\" for this setting."
        )))
    }
}

/// What the settings with a fixed list take, with the names people know. What is set now is always
/// among it.
fn choices(now: Option<&Element>) -> Value {
    let list = |all: &mut dyn Iterator<Item = (String, String)>| all.map(|(v, l)| json!({ "value": v, "label": l })).collect::<Vec<_>>();
    let mut out = serde_json::Map::new();
    for (field, kind) in DATA_FIELDS {
        if let Some(own) = named(kind) {
            let is = now.and_then(|d| d.child_text(field)).unwrap_or("").trim();
            let stale = setup::TEXT_SIZE.iter().filter(|c| kind.ends_with("size") && c.0 == is && !own.contains(c));
            out.insert(field.to_string(), json!(list(&mut stale.chain(own).map(|(v, l)| (v.to_string(), l.to_string())))));
        }
    }
    out.insert("nominal_voltage".into(), json!(list(&mut VOLTS.iter().map(|v| (v.to_string(), format!("{v} V"))))));
    out.insert("country".into(), json!(list(&mut countries().map(|(v, l)| (v.to_string(), l.to_string())))));
    Value::Object(out)
}

/// `set_project`: change one project setting, then read it back.
///
/// Wire, by field:
/// - `name`: `EditItemName` on the project item.
/// - `latitude`, `longitude`, `zipcode`, `timezone`, `country` (`value` = code, `value2` =
///   name), `locale` (`value`, `value2` = secondary, `value3` = encoding): the Director's
///   own `Set*` calls, with the parameter names its handler reads.
/// - everything else (24-hour clock, temperature scale, lighting defaults): `EditItemData`.
///   For the project the controller looks for `<itemdata>` **inside** the element that is sent
///   (every other item takes `<itemdata>` itself); without that it answers and does nothing.
///   Only the parts that are there are changed, except in the lighting block, see [`ALONE`].
///
/// Composer warns that a controller restarts when its time zone changes, so that one asks for
/// `confirm: true` and is not put on the undo list: taking it back would restart it again. The
/// answer says so, and what it was.
pub async fn set_project(ctx: &Ctx, args: &Args) -> AreaResult {
    let field = args.str("field")?.to_string();
    if field == "position" {
        return Box::pin(set_position(ctx, args.str("value")?)).await;
    }
    if field == "timezone" && !ctx.is_practice() && !args.bool_or("confirm", false)? {
        return Err(AreaError::new(
            409,
            "needs_confirmation",
            "Nothing was changed. The controller restarts when its time zone changes, and until it is back nothing in the house can be controlled. Send confirm: true to do it.",
        ));
    }
    if field == "cidr_rules" && !ctx.is_practice() && !args.bool_or("confirm", false)? {
        // What is no network, or would lock this program out, is said before anything is asked.
        let at = ctx.status().get("host").and_then(Value::as_str).and_then(|h| h.trim().parse().ok());
        networks(args.str("value")?, at)?;
        return Err(AreaError::new(
            409,
            "needs_confirmation",
            "Nothing was changed. Afterwards only programs in these networks can reach the controller, this one too. Send confirm: true to do it.",
        ));
    }
    let items = crate::items(ctx).await?;
    let (id, name) = root_of(&items)?;
    let before = match field.as_str() {
        "name" => Some(name),
        "timezone" | "locale" => None,
        "country" => data_text(&items, id, "country_code"),
        f => data_text(&items, id, f),
    };
    let named = data_text(&items, id, "country_name");
    let zone = if field == "timezone" { scalar(&crate::director(ctx).await?.get_timezone().await?.check()?, "timezone") } else { String::new() };
    let mut out = Box::pin(write_project(ctx, args)).await?;
    if !zone.is_empty() && out["value"] != json!(zone) {
        out["note"] = json!(format!("The time zone was {} before. Undo leaves it as it is now, because the controller would restart again. To go back, choose the old one.", zone.replace('_', " ")));
        out["before"] = json!(zone);
    }
    if let Some(before) = before {
        let mut args = json!({ "field": field, "value": before });
        if let ("country", Some(name)) = (field.as_str(), named) {
            args["value2"] = json!(name);
        }
        // Going back to what was there is the same person's wish: it does not ask a second time.
        if field == "cidr_rules" {
            args["confirm"] = json!(true);
        }
        out["undo"] = back("set_project", args);
        out["before"] = json!(before);
    }
    Ok(out)
}

/// `set_project` of `position`: latitude and longitude in one go, "28.06, -82.54".
async fn set_position(ctx: &Ctx, value: &str) -> AreaResult {
    let Some((lat, lng)) = value.split_once(',') else { return Err(not_two()) };
    let mut out = Box::pin(set_place(ctx, &Args::from(json!({ "lat": lat, "lng": lng })))).await?;
    let was = |f: &str| out["before"][f].as_str().unwrap_or("").to_string();
    let before = format!("{}, {}", was("latitude"), was("longitude"));
    (out["field"], out["value"], out["before"]) = (json!("position"), json!(format!("{}, {}", lat.trim(), lng.trim())), json!(before));
    Ok(out)
}
fn not_two() -> AreaError {
    AreaError::bad_request("This needs two numbers, for example 28.06, -82.54.")
}

/// `set_place`: city, zip code, country and the two numbers, as many as are named. All of it is looked
/// at before one is written; each is read back, and one way back covers them all.
pub async fn set_place(ctx: &Ctx, args: &Args) -> AreaResult {
    let given = |key: &str| args.get(key).filter(|v| !v.is_null()).map(|v| v.as_str().map_or_else(|| v.to_string(), |s| s.trim().to_string()));
    let named: Vec<(&str, String)> = [("country", "country"), ("city", "city_name"), ("postal", "zipcode"), ("lat", "latitude"), ("lng", "longitude")].iter().filter_map(|(key, field)| Some((*field, given(key)?))).collect();
    if named.is_empty() {
        return Err(AreaError::bad_request("Say what: city, postal, country, or lat and lng."));
    }
    let numbers: Vec<&(&str, String)> = named.iter().filter(|n| n.0.ends_with("tude")).collect();
    if numbers.len() == 1 {
        return Err(AreaError::bad_request("One of the two numbers alone is another place. Give lat and lng together."));
    }
    for (field, text) in numbers {
        let limit = if *field == "latitude" { 90.0 } else { 180.0 };
        let n: f64 = text.parse().map_err(|_| not_two())?;
        if !(-limit..=limit).contains(&n) {
            return Err(AreaError::bad_request(format!("{field} must be between -{limit} and {limit}.")));
        }
    }
    if let Some((_, code)) = named.iter().find(|n| n.0 == "country") {
        if !countries().any(|c| c.0.eq_ignore_ascii_case(code)) {
            return Err(AreaError::bad_request(format!("\"{code}\" is not a country of the list. Give its code, for example US.")));
        }
    }
    let items = crate::items(ctx).await?;
    let (id, _) = root_of(&items)?;
    let (mut before, mut undo, mut set) = (json!({}), Vec::new(), json!({}));
    for (field, value) in named {
        let was = data_text(&items, id, if field == "country" { "country_code" } else { field }).unwrap_or_default();
        before[field] = json!(was);
        if was == value {
            continue;
        }
        match Box::pin(write_project(ctx, &Args::from(json!({ "field": field, "value": value })))).await {
            Ok(v) => set[field] = v["value"].clone(),
            Err(mut e) => {
                undo.reverse();
                e.detail = Some(json!({ "undo": undo, "set": set }));
                return Err(e);
            }
        }
        // A house without a country cannot be given none again.
        if field == "country" && was.is_empty() {
            continue;
        }
        let mut args = json!({ "field": field, "value": was });
        if let ("country", Some(name)) = (field, data_text(&items, id, "country_name")) {
            args["value2"] = json!(name);
        }
        undo.push(json!({ "op": "set_project", "args": args }));
    }
    // The last one first.
    undo.reverse();
    let same = set.as_object().is_none_or(|s| s.is_empty());
    let mut out = json!({ "set": set, "before": before, "undo": undo });
    if same {
        out["unchanged"] = json!(true);
    }
    Ok(out)
}

fn data_text(items: &Items, id: i64, field: &str) -> Option<String> {
    items.element(id).and_then(|e| e.child("itemdata")).and_then(|d| d.child_text(field)).map(|t| t.trim().to_string())
}

async fn write_project(ctx: &Ctx, args: &Args) -> AreaResult {
    let field = args.str("field")?;
    let value = args.str("value")?.trim().to_string();
    let items = crate::items(ctx).await?;
    let (id, _) = root_of(&items)?;
    let d = crate::director(ctx).await?;
    let done = |ctx: &Ctx| {
        ctx.invalidate_items();
        ctx.emit(KEY, "changed", json!({ "what": "project", "id": id }));
    };
    match field {
        "name" => {
            if value.is_empty() {
                return Err(AreaError::bad_request("A project name is needed."));
            }
            d.edit_item_name(id, &value).await?.check()?;
            done(ctx);
            let fresh = crate::items_fresh(ctx).await?;
            confirm(field, &value, &root_of(&fresh)?.1)
        }
        "latitude" | "longitude" => {
            // Empty is what a new project has: no place.
            let n: f64 = if value.is_empty() { 0.0 } else { value.parse().map_err(|_| AreaError::bad_request("This needs a number, for example 40.76."))? };
            let limit = if field == "latitude" { 90.0 } else { 180.0 };
            if !(-limit..=limit).contains(&n) {
                return Err(AreaError::bad_request(format!("{field} must be between -{limit} and {limit}.")));
            }
            let back = if field == "latitude" {
                d.set_latitude(&value).await?.check()?;
                d.get_latitude().await?.check()?
            } else {
                d.set_longitude(&value).await?.check()?;
                d.get_longitude().await?.check()?
            };
            done(ctx);
            confirm(field, &value, &scalar(&back, field))
        }
        "zipcode" => {
            d.set_zipcode(&value).await?.check()?;
            done(ctx);
            confirm(field, &value, &scalar(&d.get_zipcode().await?.check()?, "zipcode"))
        }
        "timezone" => {
            // A call without a value stores an empty time zone: never send one.
            if value.is_empty() {
                return Err(AreaError::bad_request("Pick a time zone, for example America/Denver."));
            }
            d.set_timezone(&value).await?.check()?;
            done(ctx);
            confirm(field, &value, &scalar(&d.get_timezone().await?.check()?, "timezone"))
        }
        "country" => {
            let known = countries().find(|c| c.0.eq_ignore_ascii_case(&value)).map_or("", |c| c.1);
            let name = args.opt_str("value2")?.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(known).to_string();
            if value.is_empty() || name.is_empty() {
                return Err(AreaError::bad_request("A country needs its code (US) and its name."));
            }
            d.set_country(&value, &name).await?.check()?;
            done(ctx);
            let back = d.get_country().await?.check()?;
            confirm(field, &value, &scalar(&back, "country/country_code"))
        }
        "locale" => {
            if value.is_empty() {
                return Err(AreaError::bad_request("A locale needs its name, for example en-US."));
            }
            // What is not named stays: the controller refuses an empty second language.
            let now = d.get_locale().await?.check()?;
            let or = |given: Option<&str>, tag: &str| given.map(str::trim).filter(|v| !v.is_empty()).map_or_else(|| scalar(&now, tag), str::to_string);
            let secondary = or(args.opt_str("value2")?, "secondary_locale");
            let encoding = or(args.opt_str("value3")?, "encoding");
            d.set_locale(&value, &secondary, &encoding).await?.check()?;
            done(ctx);
            let back = d.get_locale().await?.check()?;
            confirm(field, &value, &scalar(&back, "locale"))
        }
        other => {
            let kind = DATA_FIELDS
                .iter()
                .find(|f| f.0 == other)
                .map(|f| f.1)
                .ok_or_else(|| AreaError::bad_request(format!("\"{other}\" is not a project setting that can be changed here.")))?;
            let text = match kind {
                "bool" => match value.to_ascii_lowercase().as_str() {
                    "true" | "1" | "on" => "True".to_string(),
                    "false" | "0" | "off" => "False".to_string(),
                    _ => return Err(AreaError::bad_request("This setting is on or off.")),
                },
                "color" => {
                    let v = value.trim_start_matches('#').to_ascii_lowercase();
                    if v.len() != 6 || !v.chars().all(|c| c.is_ascii_hexdigit()) {
                        return Err(AreaError::bad_request("A color is six hex digits, for example 0000ff."));
                    }
                    v
                }
                "networks" => networks(&value, ctx.status().get("host").and_then(Value::as_str).and_then(|h| h.trim().parse().ok()))?,
                "volts" if VOLTS.contains(&value.as_str()) => value.clone(),
                "volts" => return Err(AreaError::bad_request(format!("The mains voltage is one of {}.", VOLTS.join(", ")))),
                "scale" => match value.to_ascii_uppercase().as_str() {
                    v @ ("FAHRENHEIT" | "CELSIUS") => v.to_string(),
                    _ => return Err(AreaError::bad_request("The temperature scale is FAHRENHEIT or CELSIUS.")),
                },
                kind if named(kind).is_some() => {
                    let all = named(kind).unwrap_or_default();
                    match all.iter().find(|c| c.0 == value || c.1.eq_ignore_ascii_case(&value)) {
                        Some(c) => c.0.to_string(),
                        // The way back to a size of the other kind of keypad.
                        None if kind.ends_with("size") && setup::TEXT_SIZE.iter().any(|c| c.0 == value) => value.clone(),
                        None => return Err(AreaError::bad_request(format!("Pick one of: {}.", all.iter().map(|c| c.1).collect::<Vec<_>>().join(", ")))),
                    }
                }
                _ => value.clone(),
            };
            let fresh = crate::items_fresh(ctx).await?;
            let before = fresh.element(id).and_then(|e| e.child("itemdata")).cloned().ok_or_else(|| AreaError::internal("The project item has no settings block."))?;
            let mut data = before.clone();
            let c = data.children.iter_mut().find(|c| c.name == other).ok_or_else(|| {
                AreaError::unsupported("This controller does not keep that setting in the project, so it cannot be changed here.")
            })?;
            // Keep the letter case the controller uses for this value.
            let upper = c.text.trim().chars().any(|ch| ch.is_ascii_uppercase());
            c.text = if kind == "color" && upper { text.to_ascii_uppercase() } else { text.clone() };
            c.children.clear();
            let alone = ALONE.contains(&other);
            data.children.retain(|c| if alone { c.name == other } else { !ALONE.contains(&c.name.as_str()) });
            d.edit_item_data(id, &format!("<item>{}</item>", data.to_xml())).await?.check()?;
            done(ctx);
            let again = crate::items_fresh(ctx).await?;
            let now = again.element(id).and_then(|e| e.child("itemdata"));
            let got = now.and_then(|n| n.child_text(other)).unwrap_or("").trim().to_string();
            // The version of the project counts up by itself.
            let other_changed = before.children.iter().filter(|c| c.name != other && c.name != "project_version").find(|c| now.and_then(|n| n.child(&c.name)).map(Element::inner_xml) != Some(c.inner_xml()));
            if let Some(c) = other_changed {
                return Err(AreaError::not_confirmed(format!("More than this setting changed: \"{}\" too. Check the project settings before going on.", c.name)));
            }
            confirm(field, &text.to_ascii_lowercase(), &got.to_ascii_lowercase()).map(|_| json!({ "field": field, "value": got })).map_err(|e| {
                AreaError { message: e.message.replace(&got.to_ascii_lowercase(), &got), ..e }
            })
        }
    }
}
