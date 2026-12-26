//! Finding things in programming, and changing many scripts at once: where something is used, what
//! is broken, one device in the place of another, scripts of one keypad for the next, macros, and
//! every earlier version of every script.

mod macros;
mod model;
mod script;
mod swap;
mod uses;

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};

pub const KEY: &str = "find";

/// Every script in the words the program shows: `(device, event) -> (its event, one sentence for each step from top to bottom)`.
pub async fn words(ctx: &Ctx) -> AreaResult<std::collections::HashMap<(i64, i64), (String, Vec<String>)>> {
    // Only the sentences: what else a search needs (variables, scenes, timers, schedules) takes as long again.
    Ok(model::titled(ctx).await?.iter().map(|(k, s)| (*k, (s.title.clone(), s.lines.clone()))).collect())
}

const TARGET: &str = "{ device?: number, variable?: number (of device, or a project variable), scene?: number, timer?: number, macro?: number, schedule?: number, push?: number, email?: number, announcement?: number, inside?: boolean, missing?: boolean }";

pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers when this area is there"),
    OpInfo::read("search", "Find words, in any order, in every script and in the names of devices, variables, scenes, timers, schedules, macros, push notifications, emails and announcements").args("{ text: string, limit?: number }"),
    OpInfo::read("uses", "Everywhere one thing is used: scripts on its events, steps that use it, connections, lighting scenes, agents. lose says in words what stops working without it. inside: true also counts what is in a room").args(TARGET),
    OpInfo::read("lists", "The variables, timers, scenes, schedules, macros, push notifications, emails and announcements of the project, each with how many steps use it"),
    OpInfo::read("problems", "Look through all programming for steps that point at something that is gone, and for likely mistakes: loops without a delay, empty conditions, steps that never run, long delays"),
    OpInfo::read("swap_plan", "What a swap would move to the new device, and what has no match there. Changes nothing").args("{ from: number, to: number, steps?: boolean, events?: boolean, connections?: boolean, scenes?: boolean }"),
    OpInfo::write("swap", "Put one device in the place of another in programming, connections and lighting scenes. What has no match stays as it is. The answer holds the way back").args("{ from: number, to: number, confirm: true, steps?: boolean, events?: boolean, connections?: boolean, scenes?: boolean, dry_run?: boolean }").destroys("The old device loses its programming, connections and places in lighting scenes to the new one"),
    OpInfo::write("copy_events", "Copy the scripts on the events of one device to others like it, for example one keypad to several. replace: true also takes the place of scripts that are there and needs confirm: true").args("{ from: number, to: number[], events?: number[], replace?: boolean, confirm?: boolean, dry_run?: boolean }"),
    OpInfo::write("macro_add", "Create a macro. add_agent: true also adds the Macros agent when the project has none").args("{ name: string, add_agent?: boolean, version?: string, was?: number, scripts?: object[] }"),
    OpInfo::write("macro_rename", "Rename a macro everywhere it is used").args("{ id?: number, name?: string, to: string, dry_run?: boolean }"),
    OpInfo::write("macro_delete", "Delete a macro and its script. The controller also takes out every step that runs it").args("{ id?: number, name?: string, confirm: true, dry_run?: boolean }").destroys("The macro and its script"),
    OpInfo::write("macro_run", "Run a macro now. It does what its script says, to real devices").args("{ id?: number, name?: string }"),
    OpInfo::write("macro_step", "Put a step that runs a macro into a script. otherwise: into the Else of the If `parent`").args("{ device: number, event: number, macro: number, parent?: number, before?: number, otherwise?: boolean }"),
    OpInfo::read("history_note", "Look at all scripts now and remember, on this computer, the ones that are different since the last look"),
    OpInfo::read("history", "Earlier versions of scripts kept on this computer, newest first").args("{ device?: number, event?: number, limit?: number }"),
    OpInfo::write("history_mark", "Give this moment a name, to compare with later. Kept on this computer").args("{ name: string }").local(),
    OpInfo::read("version", "The lines of one kept version of a script").args("{ version: string }"),
    OpInfo::read("compare", "What is different: between two versions of a script (before, after), or in all programming between two times (from, to in milliseconds; to is now when left out)").args("{ before?: string, after?: string, from?: number, to?: number }"),
    OpInfo::write("restore", "Put scripts back to kept versions. The version that is there now is kept first").args("{ scripts: [{ device: number, event: number, version: string }], force?: boolean }").destroys("The script that is there now; the history on this computer keeps it"),
];

pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    match op {
        "ping" => Ok(json!({ "area": KEY, "ok": true })),
        "search" => uses::search(ctx, &a).await,
        "uses" => uses::uses(ctx, &a).await,
        "lists" => uses::lists(ctx).await,
        "problems" => uses::problems(ctx).await,
        "swap_plan" => swap::swap(ctx, &a, true).await,
        "swap" => {
            if !a.bool_or("confirm", false)? && !a.bool_or("dry_run", false)? { return Err(AreaError::bad_request("This changes many scripts at once. Look at swap_plan first, then send confirm: true.")) }
            swap::swap(ctx, &a, false).await
        }
        "copy_events" => {
            if a.bool_or("replace", false)? && !a.bool_or("confirm", false)? && !a.bool_or("dry_run", false)? { return Err(AreaError::bad_request("This takes the place of scripts that are there. Look with dry_run: true first, then send confirm: true.")) }
            swap::copy_events(ctx, &a).await
        }
        "macro_add" => macros::add(ctx, &a).await,
        "macro_rename" => macros::rename(ctx, &a).await,
        "macro_delete" => macros::delete(ctx, &a).await,
        "macro_run" => macros::run(ctx, &a).await,
        "macro_step" => macros::step(ctx, &a).await,
        "history_note" => script::note(ctx).await,
        "history" => script::list(ctx, &a).await,
        "history_mark" => script::mark(ctx, a.str("name")?).await,
        "version" => script::version(ctx, a.str("version")?).await,
        "compare" => script::compare(ctx, &a).await,
        "restore" => script::restore(ctx, &a).await,
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn every_listed_op_is_known() {
        let mut cfg = c4_ctx::CtxConfig::default();
        let dir = tempfile::tempdir().unwrap();
        cfg.data_dir = dir.path().into();
        let ctx = Ctx::new(cfg);
        for op in OPS { if let Err(e) = dispatch(op.name, json!({}), &ctx).await { assert_ne!(e.code, "unknown_op", "{}", op.name) } }
        assert_eq!(dispatch("nope", json!({}), &ctx).await.unwrap_err().code, "unknown_op");
    }
    #[tokio::test]
    async fn big_changes_ask_first() {
        let ctx = Ctx::new(c4_ctx::CtxConfig::default());
        assert!(dispatch("swap", json!({ "from": 1, "to": 2 }), &ctx).await.unwrap_err().message.contains("confirm"));
        assert!(dispatch("copy_events", json!({ "from": 1, "to": [2], "replace": true }), &ctx).await.unwrap_err().message.contains("confirm"));
    }
}
