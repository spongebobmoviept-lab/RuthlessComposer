//! Move to a new controller: the job of the vendor's migration wizard, without its remote login on the controller.
//!
//! Both controllers are in the project. The whole project is backed up, taken off the old controller, whose Director is
//! switched off, and put on the new one, whose Director is switched on. Then the connections of the old one move to the
//! new one, and the Zigbee mesh. For a second controller only the connections and the mesh move.
//!
//! * `choices` and `plan` only read. `run` needs `confirm: true` and goes on in the background: `status`, and the messages
//!   `migrate.progress`, `migrate.step` and `migrate.done`.
//! * The state is on the disk after every step (`state.rs`), so `resume` and `rollback` work after a crash too.
//! * Registering is never done here: a person does it, and the step looks whether it was done.
//! * **Not tried on a real controller.** Tried between two sealed 4.3.0 Directors with a made-up System Manager.
mod look;
mod plan;
mod report;
mod rules;
mod run;
mod state;
mod sysman;
mod wires;
mod zigbee;

use c4_ctx::{AreaError, AreaResult, Args, Ctx, OpInfo, Value};

pub const KEY: &str = "migrate";

pub const OPS: &[OpInfo] = &[
    OpInfo::read("ping", "Answers without touching the Director").local().quiet(),
    OpInfo::read("choices", "The controllers of the project: which can be the old one, which can take its place, and why the others cannot"),
    OpInfo::read("plan", "What a move from one controller to another would do: every step in words, the connections that move and those that find no place, warnings. Changes nothing. from and to are ids from choices. project: the main controller's project moves too (default for the main controller). skip: keys of connections that stay")
        .args("{ from: number, to: number, project?: boolean, wires?: boolean, zigbee?: boolean, skip?: string[], wait_minutes?: number }"),
    OpInfo::write("run", "Begin the move that plan showed, in the background. Show the plan to the person first and name both controllers. It stops at the first failure and at what only a person can do (unregistering); status tells how far it is")
        .args("{ from: number, to: number, project?: boolean, wires?: boolean, zigbee?: boolean, skip?: string[], wait_minutes?: number, confirm: boolean }")
        .destroys("The project on the old controller and whatever is on the new one, after a backup of each. The house does not work meanwhile"),
    OpInfo::write("resume", "Go on with a move that waits, failed or was broken off. go_on: true says that the person took care of what the step asked for")
        .args("{ confirm: boolean, go_on?: boolean }")
        .destroys("The same as run"),
    OpInfo::write("rollback", "Take a move back: the old controller runs its project again, from the backup made at the beginning")
        .args("{ confirm: boolean }")
        .destroys("What was changed in the project since the move"),
    OpInfo::read("stop", "Stop the running move when its present step is finished. resume goes on, rollback goes back").local(),
    OpInfo::read("status", "The move that runs, or the last one: each step, where every connection is, what state both controllers are in, and what to do next").local().quiet(),
    OpInfo::read("report", "The report of the last move as text, and the file it is in").local(),
    OpInfo::write("put_away", "Forget the last move, so that a new one can begin. Changes nothing on a controller; the backup and the report stay. One that is not finished needs confirm: true").args("{ confirm?: boolean }").local(),
];

pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    match op {
        "ping" => Ok(c4_ctx::json!({ "area": KEY, "ok": true })),
        "choices" => look::choices(ctx).await,
        "plan" => plan::plan(ctx, &a).await,
        "run" => run::run(ctx, &a).await,
        "resume" => run::resume(ctx, &a).await,
        "rollback" => run::rollback(ctx, &a).await,
        "stop" => run::stop(ctx),
        "status" => run::status(ctx),
        "report" => run::report_op(ctx),
        "put_away" => run::put_away(ctx, &a),
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}

/// An op of another area, on a task of its own: they call further ops, and all of them on one stack is more than a thread
/// has in a debug build.
pub(crate) async fn ask(ctx: &Ctx, area: &'static str, op: &str, args: Value) -> AreaResult {
    let (ctx, op) = (ctx.clone(), op.to_string());
    let task = tokio::spawn(async move {
        match area {
            "tools" => Box::pin(c4_area_tools::dispatch(&op, args, &ctx)).await,
            _ => Box::pin(c4_area_connections::dispatch(&op, args, &ctx)).await,
        }
    });
    task.await.map_err(|e| AreaError::internal(format!("{area} broke off: {e}")))?
}
