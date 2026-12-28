//! Area `programming`: the event tree, the script of an event, and the actions that can be
//! put into it.
//!
//! Reads: `GetItems` (event, command and conditional declarations), `GetAllCodeItems` (which
//! events have a script), `GetCodeItems` (one script), `GetVariables`, and the agents' own
//! lists (lighting scenes, timers, schedule entries).
//! Writes: `AddCodeItem`, `AddCodeItemToExpression`, `UpdateCodeItemCommand`, `EnableCodeItem`,
//! `MoveCodeItem`, `RemoveCodeItem`, `ExecuteCommand`. Every edit goes the same way (`edit.rs`,
//! `script.rs`): work out how the script should look, send the difference, read it back, compare.
//! A write the read-back does not show is answered as "not confirmed", never as done.
//!
//! Every edit answers with the whole script as it is now, `mark` (a fingerprint; send it as
//! `expect` with the next edit and nothing is overwritten that somebody else changed), and `undo`.

mod actions;
pub mod again;
mod agents;
mod av;
mod check;
mod controllers;
mod draft;
mod edit;
mod hardware;
mod history;
mod light;
mod model;
mod paste;
pub mod remap;
pub mod planned;
mod proxies;
mod run;
#[cfg(any(test, feature = "sample"))]
pub mod sample;
mod screens;
mod script;
mod suggest;
mod tables;

use std::sync::Arc;
use std::time::Duration;

use c4_ctx::c4_core::decode::{self, ItemNode};
use c4_ctx::c4_core::payload::item_type;
use c4_ctx::c4_core::{Director, cmd_param};
use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};

use actions::{AgentData, Built, Proj};
pub use model::shown_name;
use model::{Names, PROGRAMMING_CONTROL, VARIABLES_AGENT};
use script::{Line, Script};

/// The programming of one `<event>` of a project's `event_mgr`, as a plan reads it: the script
/// line for line (ids, nesting and each step's `enabled` kept), and whether the whole event is
/// switched off (Composer: Disable Event). c4-area-plan's `from_house` uses this to pull a live
/// house's programming into a plan for reading. The empty shell line around the steps is taken off.
pub fn event_lines(event: &c4_ctx::c4_core::xml::Element) -> (Value, bool) {
    (script::lines_json(&script::of_reply(event)), script::off_of_reply(event))
}

pub use paste::script_uses;

/// The area key: `POST /api/programming/<op>`.
pub const KEY: &str = "programming";

/// Every op of this area.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director"),
    OpInfo::read("tree", "The project tree for programming: every item with how many of its events have a script, plus every variable"),
    OpInfo::read("events", "The events of one item (or of one variable), each with its sentence and how many steps its script has")
        .args("{ id: number, variable?: number }"),
    OpInfo::read("script", "The script of one event: nested steps with the plain-English line Composer shows, enabled state and stored command")
        .args("{ device: number, event: number }"),
    OpInfo::read("all", "Every event that has a script, with its sentence, its script as indented text, and whether the whole event is disabled (event_off). Use it to search the whole programming"),
    OpInfo::read("actions", "What can be added for one item (or one variable): commands and conditionals with the values each needs, and the flow controls (Else, Break, Stop, Delay)")
        .args("{ id: number, variable?: number }"),
    OpInfo::read("preview", "The sentence an action would add, without adding it").args("{ action: {...} } (see add_step)").quiet(),
    OpInfo::read("param_list", "The choices a driver offers for one parameter of one of its commands (asks the driver)")
        .args("{ device: number, command: string, param: string }"),
    OpInfo::read("custom_list", "One level of a list a driver lets one browse for a value of one of its commands (stations, playlists, favorites): its entries with text and value, which of them are folders, the way back, and how it can be searched. value: the folder to open, or the value chosen now (empty: the top). The value of an entry goes into the action, its text as \"<param>:text\" beside it")
        .args("{ device: number, command: string, param: string, value?: string, search?: string, filter?: string }"),
    OpInfo::read("uses", "Every script that uses an item, as event sentence and matching lines").args("{ id: number }"),
    OpInfo::read("item_info", "What one item's driver declares for programming: events, commands, conditionals").args("{ id: number }"),
    OpInfo::read("suggest", "Turn typed words into lines for a script: \"turn on kitchen lights\", \"delay 10 s\", \"if night\", \"# note\". Best match first; put its action in add_step (or join_condition when it has a join). One with a condition instead (\"if a and b\") goes in as { condition, loop }. guessed: a part of it was not said, so ask before adding it")
        .args("{ text: string, limit?: number, device?: number, event?: number (the script it is for: its own room comes first) }"),
    OpInfo::read("export", "A script, or some of its lines, as readable text and as XML that check_paste and paste take back, in this project or another")
        .args("{ device: number, event: number, steps?: number[] }"),
    OpInfo::read("check_paste", "Read programming XML (from export or from Composer) without changing anything: its lines, and which items and variables this project does not have")
        .args("{ xml: string, map?: { [key: string]: string } }"),
    OpInfo::read("history", "The versions of one event's script this program has seen, newest first, with what changed. Kept on this computer")
        .args("{ device: number, event: number }"),
    OpInfo::write("add_step", "Add a step to an event's script. parent = id of the If / Else / While to nest under (0 = top level), before = id of the step to insert before (0 = at the end). otherwise: into the Else of the If `parent`; an Else is made when there is none")
        .args("{ device: number, event: number, parent?: number, before?: number, otherwise?: boolean, action: { device: number, variable?: number, key: string, values?: object, loop?: boolean }, expect?: string }. For several conditions at once instead of action: condition (see set_condition) and loop?: boolean"),
    OpInfo::write("update_step", "Replace what an existing step does (same action shape as add_step). test = which condition, counted from 0, when an If or While has several")
        .args("{ device: number, event: number, step: number, test?: number, action: {...}, expect?: string }"),
    OpInfo::write("join_condition", "Add a condition to an If or While with And or Or").args("{ device: number, event: number, step: number, join: \"and\" | \"or\", action: {...}, expect?: string }"),
    OpInfo::write("set_condition", "Give an If or While a whole new test, with groups: { all: [..] }, { any: [..] }, and { action: {...} } or a condition as the script op gave it")
        .args("{ device: number, event: number, step: number, condition: object, expect?: string }"),
    OpInfo::write("set_kind", "Turn an If into a While or back; its test and its steps stay. An If with an Else cannot become a While")
        .args("{ device: number, event: number, step: number, kind: \"if\" | \"while\", expect?: string }"),
    OpInfo::write("enable_step", "Enable or disable one step or several").args("{ device: number, event: number, step?: number, steps?: number[], enabled: boolean, expect?: string }"),
    OpInfo::write("move_step", "Move a step, or several, inside its event: under parent (0 = top level), before a step (0 = at the end). otherwise: into the Else of the If `parent`; an Else is made when there is none")
        .args("{ device: number, event: number, step?: number, steps?: number[], parent?: number, before?: number, otherwise?: boolean, expect?: string }"),
    OpInfo::write("remove_step", "Delete one step or several, with everything nested under them. An If takes its Else along")
        .args("{ device: number, event: number, step?: number, steps?: number[], expect?: string }"),
    OpInfo::write("replace_device", "Find and Replace inside one script (Composer): every line about one device or room is made to act on another one that can do the same. steps: only these lines, with what is inside them. Lines the other one cannot do stay, and the answer says how many")
        .args("{ device: number, event: number, find: number, with: number, find_variable?: number, with_variable?: number (both: one variable for another of its type), steps?: number[], alone?: boolean (not what is inside those steps), expect?: string }"),
    OpInfo::read("replace_list", "What the lines of a script are about (used, with their steps), and what can stand in for one of them (fits): things of the same type").args("{ device: number, event: number, find?: number, find_variable?: number }"),
    OpInfo::write("enable_event", "Switch a whole event off, or on again (Composer: Disable Event, Enable Event). Off, its script is kept and does not run when the event happens")
        .args("{ device: number, event: number, enabled: boolean }"),
    OpInfo::write("set_owner", "Say whose line it is (Composer: Change Owner): the dealer's, or the customer's, who can then change it in the customer's own programming. Only a command or a comment at the top level of a script")
        .args("{ device: number, event: number, step: number (or steps: number[]; one of the two is needed), owner: \"customer\" | \"dealer\" }"),
    OpInfo::write("delay_to_timer", "Use a timer instead of a Delay: the lines behind the Delay go into the script of the timer, which runs when it expires, and the timer is started where the Delay was. Only where nothing else runs afterwards. A timer can be stopped, a Delay cannot")
        .args("{ device: number, event: number, step: number (the Delay), timer: number, expect?: string }"),
    OpInfo::write("ai_ask", "A person says in his own words what the house should do, and the AI of this computer drafts the lines for it. It only looks at the open system: nothing is written before the person accepts the draft. Answers at once; ai tells how far it is. more: true goes on with the talk before")
        .args("{ text: string, files?: string[], more?: boolean, device?: number, event?: number (the event that is open) }").local().person(),
    OpInfo::read("ai", "How far the AI is: state, steps, said, talk; drafts: the lines it wants to put into which event, with their XML; needs: what the project lacks for it").quiet(),
    OpInfo::read("ai_stop", "Stop the AI that drafts programming"),
    OpInfo::read("ai_drop", "Forget the drafts of the AI: they were refused, or they stand in their scripts now"),
    OpInfo::read("ai_new", "Forget the talk with the AI about programming, and its drafts"),
    OpInfo::write("clear_event", "Delete every step of an event's script").args("{ device: number, event: number, expect?: string }"),
    OpInfo::write("copy_steps", "Copy steps (with what is nested under them) from one event into another, or duplicate them in the same event")
        .args("{ from_device: number, from_event: number, steps: number[], device: number, event: number, parent?: number, before?: number, otherwise?: boolean, expect?: string }"),
    OpInfo::write("paste", "Put programming XML into a script. map says what stands for an item or variable this project does not have (keys and choices from check_paste). replace: the whole script becomes this")
        .args("{ device: number, event: number, parent?: number, before?: number, otherwise?: boolean, replace?: boolean, xml: string, map?: { [key: string]: string }, expect?: string }"),
    OpInfo::write("restore", "Make an event's script exactly this one: `lines` of a script reply or of a history version. Used by Undo")
        .args("{ device: number, event: number, script: object[], expect?: string }"),
    OpInfo::write("execute", "Run an event's script on the controller now. This sends real commands to real devices")
        .args("{ device: number, event: number }"),
    OpInfo::write("press", "Send one command of an item to that item now, as the actions op lists it, with its values. It goes straight to the device, whatever its room plays or shows. This works on the real house. One that restarts, clears or removes something needs confirm: true")
        .args("{ device: number, key: string, values?: object, confirm?: boolean }"),
    OpInfo::write("run_steps", "Run only some lines of a script now, or everything from one line on. This sends real commands to real devices. It uses a scratch script that is taken away afterwards")
        .args("{ device: number, event: number, steps?: number[], from?: number }"),
];

/// Run one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    match op {
        "ping" => Ok(json!({ "area": KEY, "pong": true })),
        "tree" => Box::pin(tree(ctx)).await,
        "events" => Box::pin(events(ctx, a.i64("id")?, a.opt_i64("variable")?)).await,
        "script" => Box::pin(script(ctx, a.i64("device")?, a.i64("event")?)).await,
        "all" => Box::pin(all(ctx)).await,
        "actions" => Box::pin(actions_op(ctx, a.i64("id")?, a.opt_i64("variable")?)).await,
        "preview" => Box::pin(preview(ctx, a.value("action")?)).await,
        "param_list" => Box::pin(param_list(ctx, a.i64("device")?, a.str("command")?, a.str("param")?)).await,
        "custom_list" => Box::pin(custom_list(ctx, a.i64("device")?, a.str("command")?, a.str("param")?, a.str_or("value", "")?, a.str_or("search", "")?, a.str_or("filter", "")?)).await,
        "uses" => Box::pin(uses(ctx, a.i64("id")?)).await,
        "item_info" => Box::pin(item_info(ctx, a.i64("id")?)).await,
        "suggest" => Box::pin(suggest::op(ctx, a.str("text")?, a.i64_or("limit", 12)?.clamp(1, 50) as usize, a.get("device").and_then(Value::as_i64).zip(a.get("event").and_then(Value::as_i64)))).await,
        "export" => Box::pin(paste::export(ctx, a.i64("device")?, a.i64("event")?, if a.has("steps") { Some(a.list_i64("steps")?) } else { None })).await,
        "check_paste" => Box::pin(paste::check(ctx, &a)).await,
        "paste" => Box::pin(paste::paste(ctx, &a)).await,
        "history" => Box::pin(history::op(ctx, a.i64("device")?, a.i64("event")?)).await,
        "restore" if a.has("moved") => Box::pin(again::restore(ctx, &a)).await,
        "add_step" | "update_step" | "join_condition" | "set_condition" | "set_kind" | "enable_step" | "move_step" | "remove_step" | "clear_event" | "restore" | "replace_device" => Box::pin(edit::run(ctx, op, &a, vec![])).await,
        "replace_list" => { let p = load(ctx).await?; let l = read_script(&ctx.director().await?, a.i64("device")?, a.i64("event")?).await?; let v = a.opt_i64("find_variable")?; Ok(edit::replace_list(&p, &l, a.opt_i64("find")?.map(|f| (f, v)))) }
        "delay_to_timer" => Box::pin(edit::delay_to_timer(ctx, &a)).await,
        "ai_ask" => Box::pin(draft::ask(ctx, a.str("text")?, a.get("files").and_then(Value::as_array).into_iter().flatten().filter_map(|f| f.as_str().map(Into::into)).collect(), a.bool_or("more", false)?, a.opt_i64("device")?.zip(a.opt_i64("event")?))).await,
        "ai" => Ok(draft::follow()),
        "ai_stop" => Ok(json!({ "stopping": c4_ai::stop(draft::PLACE) })),
        "ai_drop" => Ok(draft::drop_all()),
        "ai_new" => draft::forget(),
        "enable_event" => Box::pin(edit::enable_event(ctx, a.i64("device")?, a.i64("event")?, a.bool("enabled")?)).await,
        "set_owner" => Box::pin(edit::set_owner(ctx, &a)).await,
        "copy_steps" => {
            let ids = a.list_i64("steps")?;
            if ids.is_empty() { return Err(AreaError::bad_request("Pick at least one line to copy.")) }
            let from = read_script(&ctx.director().await?, a.i64("from_device")?, a.i64("from_event")?).await?;
            Box::pin(edit::run(ctx, op, &a, edit::picked(&from, &ids)?)).await
        }
        "execute" => Box::pin(run::whole(ctx, a.i64("device")?, a.i64("event")?)).await,
        "press" => Box::pin(run::press(ctx, a.i64("device")?, a.str("key")?, a.get("values").cloned().unwrap_or(json!({})), a.bool_or("confirm", false)?)).await,
        "run_steps" => Box::pin(run::part(ctx, a.i64("device")?, a.i64("event")?, if a.has("steps") { a.list_i64("steps")? } else { vec![] }, a.opt_i64("from")?)).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

// ------------------------------------------------------------------------------ loading

fn agent_id(items: &c4_ctx::Items, file: &str) -> Option<i64> {
    items.all().into_iter().find(|n| n.driver_file.as_deref() == Some(file)).map(|n| n.id)
}

fn child_or_attr(e: &c4_ctx::c4_core::xml::Element, name: &str) -> Option<String> {
    e.attr(name)
        .map(str::to_string)
        .or_else(|| e.child_text(name).map(|t| t.trim().to_string()))
        .filter(|t| !t.is_empty())
}

/// The agents' lists. Each one is best effort: an agent that does not answer gives an empty
/// list, and the rest of the view still works.
async fn load_agents(ctx: &Ctx, items: &c4_ctx::Items) -> AreaResult<AgentData> {
    let d = ctx.director().await?;
    let mut out = AgentData::default();
    if let Some(al) = agent_id(items, "control4_agent_adv_lighting.c4i") {
        match d.get_scene_list(al).await.map_err(AreaError::from).and_then(|r| r.check().map_err(AreaError::from)) {
            Ok(r) => {
                for s in r.root.iter("scene_info") {
                    if let (Some(id), Some(name)) = (child_or_attr(s, "scene_id").and_then(|t| t.parse().ok()), child_or_attr(s, "name")) {
                        out.scenes.push((id, name));
                    }
                }
            }
            Err(e) => { tracing::warn!("programming: the lighting scene list could not be read: {}", e.message); out.silent.push("control4_agent_adv_lighting.c4i") }
        }
    }
    if let Some(t) = agent_id(items, "control4_agent_timer.c4i") {
        match d.send_to_device(t, "GetTimers", "").await.map_err(AreaError::from).and_then(|r| r.check().map_err(AreaError::from)) {
            Ok(r) => {
                for e in r.root.iter("timer") {
                    if let (Some(id), Some(name)) = (child_or_attr(e, "id").and_then(|t| t.parse().ok()), child_or_attr(e, "name")) {
                        out.timers.push((id, name));
                    }
                }
            }
            Err(e) => { tracing::warn!("programming: the timer list could not be read: {}", e.message); out.silent.push("control4_agent_timer.c4i") }
        }
    }
    for (file, _, _, _, _, _, _) in actions::RUN {
        let Some(id) = agent_id(items, file) else { continue };
        let (ask, row, key) = match *file {
            "control4_agent_macros.c4i" => ("GET_MACROS", "macro", "id"),
            "control4_agent_notification.c4i" => ("GET_TEMPLATE_LIST", "template", "templateid"),
            _ => ("get_announcements", "announcement", "id"),
        };
        match d.send_to_device(id, ask, "").await.map_err(AreaError::from).and_then(|r| r.check().map_err(AreaError::from)) {
            Ok(r) => {
                let list = r.root.iter(row).filter_map(|e| Some((child_or_attr(e, key)?.parse().ok()?, child_or_attr(e, "name")?))).collect();
                match *file {
                    "control4_agent_macros.c4i" => out.macros = list,
                    "control4_agent_notification.c4i" => out.pushes = list,
                    _ => { out.announcements = list; out.mute = r.root.iter(row).filter_map(|e| Some((child_or_attr(e, key)?.parse().ok()?, actions::mute(e)?))).collect() }
                }
            }
            Err(e) => { tracing::warn!("programming: the list of {file} could not be read: {}", e.message); out.silent.push(file) }
        }
    }
    // Whom an intercom can call. They all say the same, so one is asked.
    if agent_id(items, agents::INTERCOM).is_some() && let Some(one) = items.all().iter().find(|n| n.item_type == 7 && n.driver_file.as_deref() == Some(screens::WHO)) {
        let mut all = vec![];
        for (ask, tag) in screens::CALLS { if let Ok(r) = d.send_to_device(one.id, ask, "").await { all.extend(r.root.iter(tag).cloned()) } }
        out.lists.insert(screens::WHO, screens::whom(all));
    }
    for (file, ask) in agents::LISTS {
        let Some(id) = agent_id(items, file) else { continue };
        match d.send_to_device(id, ask, "").await.map_err(AreaError::from).and_then(|r| r.check().map_err(AreaError::from)) {
            Ok(r) => { out.lists.insert(file, r.root.clone()); }
            Err(e) => { tracing::warn!("programming: the list of {file} could not be read: {}", e.message); out.silent.push(file) }
        }
    }
    if agent_id(items, "control4_agent_scheduler.c4i").is_some() {
        match d.get_schedules().await.map_err(AreaError::from).and_then(|r| r.check().map_err(AreaError::from)) {
            Ok(r) => {
                for e in r.root.iter("entry") {
                    if let Some(id) = child_or_attr(e, "eventid").and_then(|t| t.parse().ok()) {
                        out.schedules.push((id, child_or_attr(e, "description").unwrap_or_else(|| format!("entry {id}"))));
                    }
                }
            }
            Err(e) => tracing::warn!("programming: the schedule could not be read: {}", e.message),
        }
    }
    Ok(out)
}

/// Every script. Our own edits are written into it, so it need not be read again after each one;
/// what another program changes shows after the minute at the latest, or when that event is opened.
const CODE: &str = "programming:code";
const CODE_TTL: Duration = Duration::from_secs(60);

/// The variables, and what the lights say of themselves in them.
async fn vars_of(ctx: &Ctx) -> AreaResult<Arc<(Arc<Vec<decode::Variable>>, proxies::Setups)>> {
    ctx.cached("programming:vars", Duration::from_secs(20), || async {
        let r = ctx.director().await?.get_variables(false).await?.check()?;
        Ok((Arc::new(decode::variables(&r.root)), light::itself(&r.root)))
    })
    .await
}
async fn agents_of(ctx: &Ctx, items: &Arc<c4_ctx::Items>) -> AreaResult<Arc<AgentData>> {
    let items = items.clone();
    ctx.cached("programming:agents", Duration::from_secs(30), || async move { load_agents(ctx, &items).await }).await
}
async fn code_of(ctx: &Ctx) -> AreaResult<Arc<Vec<Script>>> {
    ctx.cached(CODE, CODE_TTL, || async {
        let r = ctx.director().await?.get_code_items().await?.check()?;
        let mut all = script::all_of_reply(&r.root);
        // The scratch script of "run this line" is nobody's programming.
        all.retain(|e| (e.device_id, e.event_id) != run::SCRATCH);
        Ok(all)
    })
    .await
}
const DECL: &str = "programming:decl";
const DECL_TTL: Duration = Duration::from_secs(300);
/// The last [`DECL`]. It outlives a device that comes or goes: the others still declare what they did, and to ask all of them
/// again is the longest answer there is (5.5 MB and 3 to 5 s on a big house over a remote connection).
const TOLD: &str = "programming:told";
/// More new items than this are no smaller question.
const FEW: usize = 40;
/// So long after it came, a device may still declare more than before.
const STARTING: Duration = Duration::from_secs(60);

/// What the items declare, read anew: only of what is new when the rest is known.
async fn declared(ctx: &Ctx, items: &c4_ctx::Items) -> AreaResult<actions::Declared> {
    let d = ctx.director().await?;
    let now: std::collections::HashSet<i64> = items.all().iter().map(|n| n.id).collect();
    let was = ctx.kept::<Arc<actions::Declared>>(TOLD, DECL_TTL).filter(|w| w.whole.is_some_and(|t| t.elapsed() < DECL_TTL));
    let mut all = match was.map(|w| w.without_gone(&now)).filter(|(_, new)| new.len() <= FEW) {
        Some((mut all, new)) => {
            let ask: Vec<i64> = new.iter().chain(all.fresh.keys()).copied().collect();
            if !ask.is_empty() {
                let more = actions::Declared::from_items(&d.get_multiple_items(&ask, None).await?.check()?.root);
                all.add(more);
            }
            all.fresh.retain(|_, since| since.elapsed() < STARTING);
            all.fresh.extend(new.into_iter().map(|id| (id, std::time::Instant::now())));
            all
        }
        None => {
            let mut all = actions::Declared { whole: Some(std::time::Instant::now()), ..actions::Declared::from_items(&d.get_items(None).await?.check()?.root) };
            // The newest that declare nothing: one of them may have been added just before.
            let mut none: Vec<i64> = items.all().iter().filter(|n| matches!(n.item_type, item_type::DRIVER | item_type::PROXY) && !all.data.contains_key(&n.id)).map(|n| n.id).collect();
            none.sort_unstable_by_key(|id| std::cmp::Reverse(*id));
            all.fresh = none.into_iter().take(8).map(|id| (id, std::time::Instant::now())).collect();
            all
        }
    };
    let silent: Vec<i64> = all.fresh.keys().copied().filter(|id| !all.data.contains_key(id)).collect();
    if !silent.is_empty() { look_again(ctx, silent) }
    all.asked.extend(now);
    let named = all.named();
    // 16384: without the declarations.
    if !named.is_empty() { all.refresh(actions::Declared::from_items(&d.get_multiple_items(&named, Some(16384)).await?.check()?.root)) }
    Ok(all)
}

/// A driver takes a few seconds to start. Its device is asked again on its own, so that its events and commands show up
/// without a click on Refresh.
fn look_again(ctx: &Ctx, ids: Vec<i64>) {
    let ctx = ctx.clone();
    tokio::spawn(async move {
        for wait in [3, 5, 12] {
            tokio::time::sleep(Duration::from_secs(wait)).await;
            // Asked anew by somebody else, or another project.
            let Some(told) = ctx.kept::<Arc<actions::Declared>>(TOLD, DECL_TTL) else { return };
            // Only those that still say nothing: another round may have found the others, and that is no news then.
            let still: Vec<i64> = ids.iter().copied().filter(|id| told.fresh.contains_key(id) && !told.data.contains_key(id)).collect();
            if still.is_empty() { return }
            let Some(d) = ctx.live() else { return };
            let Ok(r) = d.get_multiple_items(&still, None).await.and_then(|r| r.check()) else { return };
            // The answer for a driver has its device in it, also when that one was found before.
            let says = actions::Declared::from_items(&r.root).data;
            if !still.iter().any(|id| says.contains_key(id)) { continue }
            for k in [DECL, SETUPS] { ctx.invalidate(k) }
            ctx.emit(KEY, "changed", json!({}));
            // The window reads the events and the commands on screen again for this one, and for nothing else of ours.
            ctx.emit(KEY, "declared", json!({ "ids": still }));
            return;
        }
    });
}

/// Only what a script needs to be put back line by line: the items and the scripts. Nothing that names or explains it.
async fn load_bare(ctx: &Ctx) -> AreaResult<Proj> {
    let items = Box::pin(ctx.items()).await?;
    let code = code_of(ctx).await?;
    let (vars, agents) = (Arc::new(Vec::new()), Arc::new(AgentData::default()));
    let names = Names::new(&items, &vars, &agents.scenes);
    Ok(Proj { items, code, vars, agents, names, decl: Default::default(), setups: Default::default(), media: Default::default(), media_at: 0, volumes: Default::default() })
}

/// [`load`] for who only wants to read out a few scripts: what the drivers declare is asked of the devices in them, and what
/// a device says of itself of those with one of these scripts. For the whole house the first is the longest answer there is
/// (2.8 MB and 4.4 s on a real one over a remote connection), and the second a call for each device. `on`: the devices the
/// scripts are on, `about`: all that are named in them. What is not known here is read out as it stands, by its number, so
/// when anything is missing everything is read.
async fn load_few(ctx: &Ctx, on: &std::collections::HashSet<i64>, about: &std::collections::HashSet<i64>) -> AreaResult<Proj> {
    let items = Box::pin(ctx.items()).await?;
    if ctx.kept::<actions::Declared>(DECL, DECL_TTL).is_some() && ctx.kept::<Kept>(SETUPS, SETUPS_TTL).is_some() { return load(ctx).await }
    // A device and its parts belong together: the script is on one, and the other says what it is.
    let mut ids = std::collections::BTreeSet::new();
    for n in on.iter().chain(about).filter_map(|id| items.by_id(*id)) {
        let whole = items.by_id(n.parent).filter(|p| n.item_type == 7 && p.item_type == 6).unwrap_or(n);
        ids.insert(whole.id);
        if whole.item_type == 6 { ids.extend(whole.children.iter().map(|c| c.id)) }
    }
    let ids: Vec<i64> = ids.into_iter().collect();
    // Many of them are no smaller question.
    if ids.len() > 80 { return load(ctx).await }
    let d = ctx.director().await?;
    let mut decl = actions::Declared::default();
    if !ids.is_empty() {
        let Ok(r) = d.get_multiple_items(&ids, None).await.and_then(|r| r.check()) else { return load(ctx).await };
        let came: std::collections::HashSet<i64> = r.root.iter("item").filter_map(|i| i.child_text("id")?.trim().parse().ok()).collect();
        if ids.iter().any(|id| !came.contains(id)) { return load(ctx).await }
        // This answer has the names of the buttons as they are now, so they are not asked for once more.
        decl = actions::Declared::from_items(&r.root);
    }
    let (read, agents, code) = (vars_of(ctx).await?, agents_of(ctx, &items).await?, code_of(ctx).await?);
    let kinds = asked(&items, &decl).into_iter().filter(|k| on.contains(&k.0)).collect();
    let setups = Arc::new(load_setups(ctx, &items, kinds, read.1.clone(), |d| d > FIRST_LOOK).await?);
    let names = names_of(&items, &read.0, &agents, &decl);
    Ok(Proj { items, code, vars: read.0.clone(), agents, names, decl: Arc::new(decl), setups, media: Default::default(), media_at: 0, volumes: Default::default() })
}
fn names_of(items: &Arc<c4_ctx::Items>, vars: &Arc<Vec<decode::Variable>>, agents: &AgentData, decl: &actions::Declared) -> Names {
    let mut names = Names::new(items, vars, &agents.scenes);
    names.buttons = decl.keypads.clone();
    names.buttons.extend(decl.buttons.iter().map(|(k, l)| (*k, l.iter().enumerate().map(|(i, n)| (i as i64, n.clone())).collect())));
    names
}

async fn load(ctx: &Ctx) -> AreaResult<Proj> {
    let items = Box::pin(ctx.items()).await?;
    let read = vars_of(ctx).await?;
    let vars = read.0.clone();
    let agents = agents_of(ctx, &items).await?;
    let code = code_of(ctx).await?;
    // The shared item list leaves out what each driver declares and each item's saved
    // state, so this area reads the items once more in full, and keeps only those two parts.
    let decl = ctx
        .cached(DECL, DECL_TTL, || declared(ctx, &items))
        .await?;
    if ctx.kept::<Arc<actions::Declared>>(TOLD, DECL_TTL).is_none_or(|t| !Arc::ptr_eq(&*t, &decl)) {
        ctx.invalidate(TOLD);
        let keep = decl.clone();
        ctx.cached(TOLD, DECL_TTL, || async { Ok(keep) }).await?;
    }
    let setups = {
        let (decl, items) = (decl.clone(), items.clone());
        let scripted: std::collections::HashSet<i64> = code.iter().filter(|e| e.count_steps() > 0).map(|e| e.device_id).collect();
        let (first, lights) = (scripted.clone(), read.1.clone());
        let kept = {
            let (items, decl) = (items.clone(), decl.clone());
            ctx.cached(SETUPS, SETUPS_TTL, || async move {
                let kinds = asked(&items, &decl).into_iter().filter(|k| first.contains(&k.0)).collect();
                Ok(Kept { setups: Arc::new(load_setups(ctx, &items, kinds, lights, |d| d > FIRST_LOOK).await?), whole: false, at: std::time::Instant::now(), renews: Default::default() })
            }).await?
        };
        renew(ctx, &kept, &items, &decl, scripted, read.1.clone());
        kept.setups.clone()
    };
    let volumes = {
        let items = items.clone();
        ctx.cached("programming:volumes", Duration::from_secs(60), || async move {
            // 7: the connections of rooms. A room without one has no volume to set.
            let Ok(r) = ctx.director().await?.get_bindings_by_type(7, Some(false)).await else { return Ok(Default::default()) };
            Ok(volumes_of(&items, &decode::bindings(&r.root)))
        }).await?
    };
    let names = names_of(&items, &vars, &agents, &decl);
    let media = ctx.cached("programming:media", Duration::from_secs(86_400), || async { Ok(actions::Media::default()) }).await?;
    // Rooms whose lines play something say what they have, or those lines could not be read and changed.
    let plays = {
        let mut used = media.used.lock().unwrap_or_else(|e| e.into_inner());
        let at = Arc::as_ptr(&code) as usize;
        if used.0 != at { *used = (at, actions::rooms_that_play(&code)) }
        used.1.clone()
    };
    // One that said it once is asked again in the background, not while a person waits.
    let mut told: Vec<i64> = media.rooms.lock().unwrap_or_else(|e| e.into_inner()).keys().copied().collect();
    // One that did not answer is left alone for a while, or every look would wait for it again.
    told.extend(media.silent.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|s| s.1.elapsed() < SETUPS_OLD).map(|s| *s.0));
    for room in plays.into_iter().filter(|r| !told.contains(r)) { if let Err(e) = ask_media(ctx, &media, room).await { tracing::warn!("programming: room {room} did not say what it can play: {}", e.message); media.silent.lock().unwrap_or_else(|e| e.into_inner()).insert(room, std::time::Instant::now()); } }
    let media_at = media.edition.load(std::sync::atomic::Ordering::Relaxed);
    Ok(Proj { items, decl, vars, agents, code, names, setups, media, media_at, volumes })
}
/// The devices at the volume connections of every room, sound before picture.
fn volumes_of(items: &c4_ctx::Items, all: &[decode::Binding]) -> std::collections::HashMap<i64, Vec<i64>> {
    let mut out: std::collections::HashMap<i64, Vec<i64>> = Default::default();
    let mut l: Vec<_> = all.iter().filter(|b| b.classes.iter().any(|c| c.class == "AUDIO_VOLUME") && items.by_id(b.device_id).is_some_and(|n| n.item_type == 8)).collect();
    l.sort_by_key(|b| (b.device_id, b.name.starts_with("Video"), b.binding_id));
    for b in l { for e in &b.bound { let o = out.entry(b.device_id).or_default(); if !o.contains(&e.device_id) { o.push(e.device_id) } } }
    out
}
/// Ask a room what it can play, unless it said so within the last minute: Composer's five questions for its window
/// "Browse For Media" (`GET_AUDIO_MEDIA` for ALBUM, PLAYLIST and BROADCAST_AUDIO, `GET_VIDEO_MEDIA` for MOVIE and BROADCAST_VIDEO).
async fn ask_media(ctx: &Ctx, media: &actions::Media, room: i64) -> AreaResult<()> {
    let fresh = |m: &actions::Media| m.rooms.lock().unwrap_or_else(|e| e.into_inner()).get(&room).is_some_and(|x| x.0.is_none_or(|t| t.elapsed() < Duration::from_secs(60)));
    if fresh(media) { return Ok(()) }
    let d = ctx.director().await?;
    let mut all = Vec::new();
    for kind in &actions::MEDIA {
        let r = d.send_to_device(room, kind.1, &cmd_param("type", kind.0, "STRING")).await?.check()?;
        all.extend(actions::playable_in(&r.root, kind));
    }
    let mut rooms = media.rooms.lock().unwrap_or_else(|e| e.into_inner());
    if rooms.get(&room).is_none_or(|old| *old.1 != all) { media.edition.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
    rooms.insert(room, (Some(std::time::Instant::now()), Arc::new(all)));
    Ok(())
}
/// The room of an action that plays something has said what it has, before the action is built.
pub(crate) async fn ready_for(ctx: &Ctx, p: &mut Proj, action: &Value) {
    if let Some(id) = action["device"].as_i64() { know(ctx, p, id).await }
    if action["key"] != "room.media" { return }
    let Some(room) = action["device"].as_i64().filter(|r| p.items.by_id(*r).is_some_and(|n| n.item_type == 8)) else { return };
    if let Err(e) = ask_media(ctx, &p.media, room).await { tracing::warn!("programming: room {room} did not say what it can play: {}", e.message) }
    p.media_at = p.media.edition.load(std::sync::atomic::Ordering::Relaxed);
}
/// What the devices say of themselves ([`load_setups`]). Each has to be asked, one after the other, and a house has a
/// hundred of them. So nobody waits for that: the first look asks those that have a script, a device that is opened is
/// asked then ([`know`]), and the others are asked in the background. After two minutes all are asked again, there too.
struct Kept { setups: Arc<proxies::Setups>, whole: bool, at: std::time::Instant, renews: std::sync::atomic::AtomicBool }
const SETUPS: &str = "programming:setups";
/// Long: the controller's events and this program's own changes make it old before.
const SETUPS_TTL: Duration = Duration::from_secs(3600);
const SETUPS_OLD: Duration = Duration::from_secs(120);
/// So long the first look asks devices. One that is silent takes 15 seconds, and a house can have ten of them.
const FIRST_LOOK: Duration = Duration::from_secs(4);
impl Kept {
    /// It is time to ask again, and nobody does it yet. The one who gets `true` does it.
    fn due(&self) -> bool { (!self.whole || self.at.elapsed() > SETUPS_OLD) && !self.renews.swap(true, std::sync::atomic::Ordering::AcqRel) }
}
fn renew(ctx: &Ctx, kept: &Arc<Kept>, items: &Arc<c4_ctx::Items>, decl: &Arc<actions::Declared>, scripted: std::collections::HashSet<i64>, lights: proxies::Setups) {
    if !kept.due() { return }
    let (ctx, was, items, decl) = (ctx.clone(), kept.clone(), items.clone(), decl.clone());
    tokio::spawn(async move {
        let me = c4_ctx::Reader::new(c4_ctx::Urgency::Background);
        c4_ctx::read_as(&me, async {
            // The drivers' own events only of those with a script, as always: asking every driver of the house held up everything.
            let kinds = asked(&items, &decl).into_iter().filter(|k| k.1 != "lua_gen" || scripted.contains(&k.0)).collect();
            // After a change there is a newer one of these, and what this one still finds out is not used: it asks no more.
            let old = || !ctx.kept::<Kept>(SETUPS, SETUPS_TTL).is_some_and(|n| Arc::ptr_eq(&n, &was));
            let new = load_setups(&ctx, &items, kinds, lights, |_| old()).await;
            let Some(setups) = new.ok().filter(|_| !old()) else { was.renews.store(false, std::sync::atomic::Ordering::Release); return };
            // A device came or went in the meantime: this is about the project of before.
            let now = ctx.cached::<Kept, _, _>(SETUPS, SETUPS_TTL, || async { Err(AreaError::not_found("")) }).await;
            if !now.is_ok_and(|n| Arc::ptr_eq(&n, &was)) { return }
            // What is the same stays the same thing: everything that was worked out from it is still right.
            let setups = if *was.setups == setups { was.setups.clone() } else { Arc::new(setups) };
            ctx.invalidate(SETUPS);
            let _ = ctx.cached(SETUPS, SETUPS_TTL, || async { Ok(Kept { setups, whole: true, at: std::time::Instant::now(), renews: Default::default() }) }).await;
            if let Ok(media) = ctx.cached("programming:media", Duration::from_secs(86_400), || async { Ok(actions::Media::default()) }).await {
                let rooms: Vec<i64> = media.rooms.lock().unwrap_or_else(|e| e.into_inner()).keys().copied().collect();
                for r in rooms { let _ = ask_media(&ctx, &media, r).await; }
            }
        }).await
    });
}
/// What a device says of itself, before what it can do is shown or looked for: it may not be asked yet.
async fn know(ctx: &Ctx, p: &mut Proj, id: i64) {
    let mut missing: Vec<(i64, String)> = vec![];
    for id in p.group(id) {
        if p.setups.contains_key(&id) { continue }
        if let Some(k) = ask_kind(&p.items, &p.decl, id) { missing.push((id, k)) }
    }
    for (id, kind) in missing {
        let got = ctx.cached(&format!("programming:setup:{id}"), SETUPS_OLD, || async { load_setups(ctx, &p.items, vec![(id, kind)], Default::default(), |_| false).await }).await;
        match got {
            Ok(e) => if let Some(e) = e.get(&id) { let mut all = (*p.setups).clone(); all.insert(id, e.clone()); p.setups = Arc::new(all) },
            Err(e) => tracing::warn!("programming: device {id} did not say what it can do: {}", e.message),
        }
    }
}
/// The kind of a device that is asked what it can do, or nothing for one whose driver file says all of it.
fn ask_kind(items: &c4_ctx::Items, decl: &actions::Declared, id: i64) -> Option<String> {
    let kind = if items.by_id(id).is_some_and(|n| n.item_type == 8) { "room".to_string() } else if decl.data.contains_key(&id) { proxies::control(decl, id) } else { return None };
    (kind == "av_gen" || controllers::amplifier(&kind).is_some() || !proxies::asks(&kind).is_empty()).then_some(kind)
}
/// Everything of the project that is asked.
fn asked(items: &c4_ctx::Items, decl: &actions::Declared) -> Vec<(i64, String)> {
    let rooms = items.all().into_iter().filter(|n| n.item_type == 8).map(|n| n.id);
    decl.data.keys().copied().chain(rooms).collect::<std::collections::BTreeSet<i64>>().into_iter().filter_map(|id| Some((id, ask_kind(items, decl, id)?))).collect()
}
/// What each device can do that says so when it is asked, beside the lights. One that does not answer goes by its driver file.
/// `kinds`: who is asked, with its kind ([`asked`]). Asking every driver of the house first held up the whole program for
/// minutes when a few were slow (seen live on 2026-12-25), so that is never done while somebody waits.
async fn load_setups(ctx: &Ctx, items: &c4_ctx::Items, kinds: Vec<(i64, String)>, mut out: proxies::Setups, until: impl Fn(Duration) -> bool) -> AreaResult<proxies::Setups> {
    if kinds.is_empty() { return Ok(out) }
    let d = ctx.director().await?;
    let from = tokio::time::Instant::now();
    for (id, kind) in kinds {
        // Somebody waits: the others are asked in the background ([`renew`]).
        if until(from.elapsed()) { break }
        if kind == "av_gen" {
            if let Some(file) = items.by_id(id).and_then(|n| n.driver_file.clone()) && let Ok(r) = d.get_project_c4i(Some(&file)).await { out.insert(id, (hardware::codes(&r.root), Default::default())); }
            continue;
        }
        // An amplifier answers later and to everybody. What it would say stands in its state.
        if controllers::amplifier(&kind).is_some() {
            if let Ok(r) = d.get_item(id).await && let Some(s) = r.root.iter("state").next().and_then(|s| controllers::sounds(&s.text)) { out.insert(id, (s, Default::default())); }
            continue;
        }
        let mut got = vec![];
        // Who did not answer the first question is not asked the next one.
        for (ask, tag) in proxies::asks(&kind) { match d.send_to_device(id, ask, "").await { Ok(r) => got.push(r.root.iter(tag).next().cloned()), Err(c4_ctx::c4_core::Error::Timeout { .. } | c4_ctx::c4_core::Error::Quiet { .. }) => { got.push(None); break } Err(_) => got.push(None) } }
        let mut got = got.into_iter();
        // Without its scale the numbers of a thermostat say nothing.
        if let Some(mut setup) = got.next().flatten() && let Some(state) = got.next().flatten().or_else(|| (kind != "thermostatV2").then(Default::default)) {
            screens::slim(&kind, &mut setup);
            out.insert(id, (setup, state));
        }
    }
    Ok(out)
}

/// One event's script, read now.
async fn read_script(d: &Director, device: i64, event: i64) -> AreaResult<Vec<Line>> {
    Ok(script::of_reply(&d.get_event_code_items(device, event).await?.check()?.root))
}
/// The same, and whether the whole event is switched off.
async fn read_event(d: &Director, device: i64, event: i64) -> AreaResult<(Vec<Line>, bool)> {
    let r = d.get_event_code_items(device, event).await?.check()?;
    Ok((script::of_reply(&r.root), script::off_of_reply(&r.root)))
}

/// This is how the script of an event is now: keep the list of all scripts right.
/// `off`: the event is switched off, when that was just read; else it is as the list has it.
async fn remember(ctx: &Ctx, p: &Proj, device: i64, event: i64, now: &[Line], off: Option<bool>) {
    let at = p.code.iter().position(|e| e.device_id == device && e.event_id == event);
    let off = off.unwrap_or_else(|| at.is_some_and(|i| p.code[i].off));
    if at.map_or(&[][..], |i| &p.code[i].steps) == now && at.is_some_and(|i| p.code[i].off) == off { return }
    let mut all = (*p.code).clone();
    let new = Script { device_id: device, event_id: event, steps: now.to_vec(), off };
    match at { Some(i) => all[i] = new, None => all.push(new) }
    ctx.invalidate(CODE);
    let _ = ctx.cached(CODE, CODE_TTL, || async { Ok(all) }).await;
}

// ------------------------------------------------------------------------------ reads

fn tree_node(p: &Proj, n: &ItemNode, scripted: &std::collections::HashMap<i64, usize>) -> Value {
    // A device with exactly one proxy is one node, shown under the proxy's name.
    let (shown, also): (&ItemNode, Option<&ItemNode>) =
        if n.item_type == 6 && n.children.len() == 1 && n.children[0].item_type == 7 { (&n.children[0], Some(n)) } else { (n, None) };
    let count = scripted.get(&shown.id).copied().unwrap_or(0) + also.and_then(|a| scripted.get(&a.id)).copied().unwrap_or(0);
    let children: Vec<Value> = if also.is_some() { vec![] } else { n.children.iter().map(|c| tree_node(p, c, scripted)).collect() };
    json!({
        "id": shown.id,
        "also": also.map(|a| a.id),
        "name": shown.name,
        "type": shown.item_type,
        "driver": also.unwrap_or(shown).driver_file,
        "proxy": shown.driver_file,
        "scripted": count,
        "names": p.agents.names(shown.driver_file.as_deref().unwrap_or("")),
        "children": children,
    })
}

async fn tree(ctx: &Ctx) -> AreaResult {
    Ok(tree_json(&load(ctx).await?))
}
fn tree_json(p: &Proj) -> Value {
    let scripted = actions::scripted_by_device(&p.code);
    let nodes: Vec<Value> = p.items.tree.iter().map(|n| tree_node(p, n, &scripted)).collect();
    let vars: Vec<Value> = p
        .vars
        .iter()
        .map(|v| {
            json!({
                "device": v.device_id, "id": v.variable_id, "name": v.name, "type": v.var_type,
                "readonly": v.readonly, "hidden": v.hidden, "value": v.value,
                "scripted": if v.device_id == VARIABLES_AGENT { p.step_count(v.device_id, v.variable_id) } else { 0 },
            })
        })
        .collect();
    let events_with_script = p.code.iter().filter(|e| e.count_steps() > 0).count();
    let steps: usize = p.code.iter().map(|e| e.count_steps()).sum();
    json!({
        "nodes": nodes,
        "variables": vars,
        "variables_agent": VARIABLES_AGENT,
        "variables_scripted": scripted.get(&VARIABLES_AGENT).copied().unwrap_or(0),
        "events_with_script": events_with_script,
        "steps": steps,
    })
}

async fn events(ctx: &Ctx, id: i64, variable: Option<i64>) -> AreaResult {
    let mut p = load(ctx).await?;
    know(ctx, &mut p, id).await;
    events_json(&p, id, variable)
}
fn events_json(p: &Proj, id: i64, variable: Option<i64>) -> AreaResult {
    if !matches!(id, VARIABLES_AGENT | PROGRAMMING_CONTROL) && p.items.by_id(id).is_none() {
        return Err(AreaError::not_found(format!("There is no item {id} in the project.")));
    }
    let list = actions::events_for(p, id, variable);
    let note = if variable.is_some() && id != VARIABLES_AGENT {
        Some("Only the project's own variables (under Variables) have a \"changes\" event this program knows how to address.")
    } else {
        None
    };
    Ok(json!({
        "id": id,
        "variable": variable,
        "name": match variable { Some(v) => p.names.var_path(id, v), None => p.names.device_path(id) },
        "events": list,
        "note": note,
    }))
}

fn step_full(p: &Proj, s: &Line) -> Value {
    let mut v = model::step_json(s, &p.names);
    if let Some(a) = actions::action_of(p, s.kind, s.device, &s.display, &s.xml) { v["action"] = a }
    if s.is_test() { v["test"] = edit::cond_json(p, &model::Cond::of(s)) }
    v["steps"] = Value::Array(s.steps.iter().map(|c| step_full(p, c)).collect());
    v
}

fn script_json(p: &Proj, device: i64, event: i64, steps: &[Line]) -> Value {
    let mut lines = Vec::new();
    model::script_text(steps, &p.names, 0, &mut lines);
    json!({
        "device": device,
        "event": event,
        "device_name": p.names.device_path(device),
        "title": actions::event_text(p, device, event),
        "step_count": steps.iter().map(Line::count).sum::<usize>(),
        "steps": steps.iter().map(|s| step_full(p, s)).collect::<Vec<_>>(),
        "text": lines.join("\n"),
        "mark": script::print(steps),
        "lines": script::lines_json(steps),
        "warnings": check::warnings(p, device, event, steps),
        "event_off": p.code.iter().any(|e| e.device_id == device && e.event_id == event && e.off),
    })
}

async fn script(ctx: &Ctx, device: i64, event: i64) -> AreaResult {
    let mut p = load(ctx).await?;
    know(ctx, &mut p, device).await;
    let d = ctx.director().await?;
    let (steps, off) = read_event(&d, device, event).await?;
    remember(ctx, &p, device, event, &steps, Some(off)).await;
    let mut out = script_json(&p, device, event, &steps);
    out["event_off"] = json!(off);
    out["last"] = history::last(ctx, device, event, &steps);
    // The timer was taken back, the macro deleted: nothing can start a script here any more.
    if steps.is_empty() && !actions::is_there(&p, device, event) {
        // Something new may not be in the lists yet.
        for k in ["programming:agents", "programming:vars", DECL, TOLD, "programming:setups"] { ctx.invalidate(k) }
        p = Box::pin(load(ctx)).await?;
        know(ctx, &mut p, device).await;
        if actions::is_there(&p, device, event) { out["title"] = json!(actions::event_text(&p, device, event)) } else { out["gone"] = json!(true) }
    }
    Ok(out)
}

async fn all(ctx: &Ctx) -> AreaResult {
    let p = load(ctx).await?;
    let mut out = Vec::new();
    for e in p.code.iter().filter(|e| e.count_steps() > 0) {
        let mut lines = Vec::new();
        model::script_text(&e.steps, &p.names, 0, &mut lines);
        out.push(json!({
            "device": e.device_id,
            "event": e.event_id,
            "device_name": p.names.device_path(e.device_id),
            "title": actions::event_text(&p, e.device_id, e.event_id),
            "step_count": e.count_steps(),
            "lines": lines,
            "event_off": e.off,
        }));
    }
    let steps: usize = p.code.iter().map(|e| e.count_steps()).sum();
    Ok(json!({ "event_count": out.len(), "step_count": steps, "events": out }))
}

async fn actions_op(ctx: &Ctx, id: i64, variable: Option<i64>) -> AreaResult {
    let mut p = load(ctx).await?;
    know(ctx, &mut p, id).await;
    // A room is asked what it can play when somebody looks at what it can do.
    if variable.is_none() { ready_for(ctx, &mut p, &json!({ "key": "room.media", "device": id })).await }
    actions_json(&p, id, variable)
}
fn actions_json(p: &Proj, id: i64, variable: Option<i64>) -> AreaResult {
    if !matches!(id, VARIABLES_AGENT | PROGRAMMING_CONTROL) && p.items.by_id(id).is_none() {
        return Err(AreaError::not_found(format!("There is no item {id} in the project.")));
    }
    let mut list = actions::actions_for(p, id, variable);
    if variable.is_none() { for a in &mut list { a["device"] = json!(actions::row(p, a["device"].as_i64().unwrap_or(id), a["key"].as_str().unwrap_or(""))) } }
    Ok(json!({
        "id": id,
        "variable": variable,
        "name": match variable { Some(v) => p.names.var_path(id, v), None => p.names.device_path(id) },
        "actions": list,
        "flow": actions::flow_controls(),
    }))
}

/// Build the action of a request body (`action: { device, variable?, key, values?, loop? }`).
fn build_from(p: &Proj, action: &Value) -> AreaResult<Built> {
    let device = action
        .get("device")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| AreaError::bad_request("The action needs the item it acts on (\"device\")."))?;
    let key = action
        .get("key")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AreaError::bad_request("The action needs its \"key\" (from the actions op)."))?;
    let variable = action.get("variable").and_then(|v| v.as_i64());
    let as_loop = action.get("loop").and_then(|v| v.as_bool()).unwrap_or(false);
    let empty = json!({});
    let values = action.get("values").unwrap_or(&empty);
    actions::build(p, device, variable, key, values, as_loop)
}

async fn preview(ctx: &Ctx, action: &Value) -> AreaResult {
    let mut p = load(ctx).await?;
    ready_for(ctx, &mut p, action).await;
    let b = build_from(&p, action)?;
    Ok(json!({
        "text": model::render_display(&b.display, b.device, &p.names),
        "kind": model::kind_name(b.kind),
        "device": b.device,
        "display": b.display,
        "xml": b.xml,
    }))
}

async fn param_list(ctx: &Ctx, device: i64, command: &str, param: &str) -> AreaResult {
    let p = load(ctx).await?;
    if p.items.by_id(device).is_none() { return Err(AreaError::not_found(format!("There is no item {device} in the project."))) }
    let device = actions::half(&p, device, &format!("dw:{command}"));
    // The controller answers an unknown command with an empty list, and that would read as "there is nothing to pick".
    if !actions::has_command(&p, device, command) { return Err(AreaError::not_found(format!("{} has no command \"{command}\", so it has no list for it. The op \"actions\" lists what it can do.", p.names.device_path(device)))) }
    let d = ctx.director().await?;
    let params = format!("{}{}", cmd_param("command", command, "STRING"), cmd_param("param", param, "STRING"));
    let r = d.send_to_device(device, "GET_COMMAND_PARAM_LIST", &params).await?.check()?;
    let items: Vec<String> = r.root.iter("item").map(|i| i.text.trim().to_string()).filter(|t| !t.is_empty()).collect();
    Ok(json!({ "device": device, "command": command, "param": param, "items": items }))
}

/// One level of a list a driver lets one browse (`CUSTOM_SELECT:<function>` in its file). Composer's way, seen on 4.3.0 with the
/// pretend radio: `GET_CUSTOM_SELECT_DATA { Function, Value, Search, SearchFilter }` is answered with a number (`SEQ`), and the
/// list comes a moment later as a notice of the driver, `CUSTOM_SELECT_DATA { SEQ, DATA or ERROR }`.
async fn custom_list(ctx: &Ctx, device: i64, command: &str, param: &str, value: &str, search: &str, filter: &str) -> AreaResult {
    let p = load(ctx).await?;
    let device = actions::half(&p, device, &format!("dw:{command}"));
    let (function, ways) = actions::browsed_of(&p, device, command, param).ok_or_else(|| AreaError::bad_request(format!("\"{param}\" of \"{command}\" is not a list its driver lets one browse.")))?;
    let d = ctx.director().await?;
    // Listening begins before the question: the answer can be there within a millisecond.
    let mut notices = ctx.events();
    let mut params = format!("{}{}", cmd_param("Function", &function, "STRING"), cmd_param("Value", value, "STRING"));
    if !search.trim().is_empty() { params.push_str(&cmd_param("Search", search.trim(), "STRING")) }
    if !filter.is_empty() { params.push_str(&cmd_param("SearchFilter", filter, "STRING")) }
    let r = d.send_to_device(device, "GET_CUSTOM_SELECT_DATA", &params).await?.check()?;
    let no_list = "The driver did not give a list for this value. Type the value instead.";
    let seq = r.root.iter("SEQ").next().map(|s| s.text.trim().to_string()).filter(|s| !s.is_empty()).ok_or_else(|| AreaError::fault("GET_CUSTOM_SELECT_DATA", no_list))?;
    let end = tokio::time::Instant::now() + Duration::from_secs(12);
    let list = loop {
        match tokio::time::timeout_at(end, notices.recv()).await {
            Ok(Ok(e)) if e.name == "OnDataToUI" && e.device_id() == Some(device) => if let Some(l) = actions::browse_answer(&e.root, &seq) { break l? },
            Ok(Ok(_)) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {}
            _ => return Err(AreaError::fault("GET_CUSTOM_SELECT_DATA", "The driver did not send its list in time. Try again, or type the value.")),
        }
    };
    let mut out = actions::browse_json(&list, value);
    (out["device"], out["command"], out["param"], out["at"]) = (json!(device), json!(command), json!(param), json!(value));
    // Without a search in its file the driver is never asked with words.
    out["search"] = match ways { Some(l) => json!({ "filters": l.iter().map(|(k, t)| json!({ "value": k, "label": t })).collect::<Vec<_>>() }), None => Value::Null };
    if out["search"].is_null() { out["searchable"] = json!(false) }
    Ok(out)
}

async fn uses(ctx: &Ctx, id: i64) -> AreaResult {
    let p = load(ctx).await?;
    let ids = p.group(id);
    let mut out = Vec::new();
    for e in p.code.iter() {
        let mut lines = Vec::new();
        fn walk(steps: &[Line], ids: &[i64], names: &Names, out: &mut Vec<String>) {
            for s in steps {
                let direct = std::iter::once(s).chain(&s.expr).any(|s| ids.iter().any(|d| {
                    s.device == *d || s.xml.contains(&format!("<deviceid>{d}</deviceid>")) || s.display.contains(&format!("VNAME:{d},"))
                }));
                if direct {
                    out.push(model::step_text(s, names));
                }
                walk(&s.steps, ids, names, out);
            }
        }
        walk(&e.steps, &ids, &p.names, &mut lines);
        if !lines.is_empty() {
            out.push(json!({
                "device": e.device_id, "event": e.event_id,
                "title": actions::event_text(&p, e.device_id, e.event_id),
                "lines": lines,
            }));
        }
    }
    Ok(json!({ "id": id, "name": p.names.device_path(id), "used_in": out }))
}

#[cfg(test)]
mod reading {
    use super::*;
    /// Every device of the house used to be asked before the first script was shown, and again every two minutes.
    #[test]
    fn nobody_waits_twice_for_what_the_devices_say() {
        let of = |whole: bool, ago: u64| Kept { setups: Default::default(), whole, at: std::time::Instant::now() - Duration::from_secs(ago), renews: Default::default() };
        let first = of(false, 0);
        assert!(first.due(), "the rest of the house comes in the background");
        assert!(!first.due(), "once, however often it is looked at");
        assert!(!of(true, 5).due());
        assert!(of(true, 130).due());
        assert!(SETUPS_TTL > SETUPS_OLD * 10, "the old ones stay while the new ones are read");
    }
    #[test]
    fn only_devices_that_have_something_to_say_are_asked() {
        let p = sample::house(0);
        let all = asked(&p.items, &p.decl);
        assert!(all.iter().any(|k| k.1 == "room") && all.len() < p.items.all().len(), "{all:?}");
        assert!(all.iter().all(|k| k.1 == "av_gen" || controllers::amplifier(&k.1).is_some() || !proxies::asks(&k.1).is_empty()));
        assert_eq!(ask_kind(&p.items, &p.decl, 999_999), None);
    }
}

async fn item_info(ctx: &Ctx, id: i64) -> AreaResult {
    let p = load(ctx).await?;
    let mut parts = Vec::new();
    for gid in p.group(id) {
        let Some(n) = p.items.by_id(gid) else { continue };
        let dd = p.decl.data.get(&gid);
        let list = |path: &str| -> Value {
            dd.and_then(|d: &c4_ctx::c4_core::xml::Element| d.find(path)).map(|e| e.to_json()).unwrap_or(Value::Null)
        };
        parts.push(json!({
            "id": gid, "name": n.name, "type": c4_ctx::item_type_name(n.item_type), "driver": n.driver_file,
            "events": list("events"), "commands": list("commands"), "conditionals": list("conditionals"),
            "driver_commands": list("config/commands"), "driver_events": list("config/events"),
            "driver_conditionals": list("config/conditionals"),
        }));
    }
    if parts.is_empty() {
        return Err(AreaError::not_found(format!("There is no item {id} in the project.")));
    }
    Ok(json!({ "id": id, "name": p.names.device_path(id), "items": parts }))
}
