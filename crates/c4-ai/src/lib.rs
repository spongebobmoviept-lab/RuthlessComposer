//! One way to an AI for Plan, Programming, the Workshop and whatever comes later. The person picks once which AI program of
//! this computer works inside Composer; it runs without a window, with the account the person uses it with, and gets the
//! tools the page gives it and nothing else of this computer. Without any AI nothing here is needed.
//!
//! ```no_run
//! # async fn demo(ctx: &c4_ctx::Ctx, program: c4_ctx::Program) -> c4_ctx::AreaResult {
//! use c4_ai::{Ask, Tool, Tools};
//! let tools = vec![Tool::op(&program, "programming", "events")?, Tool::op(&program, "programming", "script")?];
//! let mut ask = Ask::new("programming", "writes a script", "Every evening the porch light goes on");
//! ask.system = "You draft programming for a Control4 house ...".into();
//! ask.tools = Tools::Here(tools);
//! c4_ai::start(ctx, ask).await?;            // answers at once
//! Ok(c4_ai::follow("programming"))          // state, steps, said, error
//! # }
//! ```

pub mod door;
pub mod files;
mod leash;
mod run;
mod who;

pub use files::read_pdf_with;
pub use leash::Leash;
pub use run::{desk, end_all, follow, forget, start, stop, Ask, Event, On, Tool, Tools};
pub use who::{current, list, Ai};

use c4_ctx::{json, AreaError, AreaResult, Args, Ctx, OpInfo, Value};
use std::path::PathBuf;

/// Key of this area.
pub const KEY: &str = "ai";

/// Its ops.
pub const OPS: &[OpInfo] = &[
    OpInfo::read("list", "The AI programs that can work inside Composer: which are on this computer, which are signed in, which one is used by Plan, Programming and the Workshop. again: true asks them anew").args("{ again?: boolean }").local().quiet(),
    OpInfo::write("choose", "Pick the AI that Plan, Programming and the Workshop use. Empty: the first one that is on this computer").args("{ ai: \"claude\" | \"codex\" | \"gemini\" | \"\" }").example(r#"{"ai":"claude"}"#).local().person(),
    OpInfo::write("sign_in", "Open the sign-in of an AI program in the browser. It asks for the person's own account there; nothing of it comes through Composer").args("{ ai: string }").local().person(),
    OpInfo::write("ask", "Ask the chosen AI something, with files (PDF, Word, Excel, text, pictures). Answers at once; follow tells how far it is. system: true lets it look at the open system, as far as the person allows an AI at all. more: true goes on with the talk before. place: several can run beside each other, one in each place")
        .args("{ text: string, files?: string[], system?: boolean, more?: boolean, place?: string }").example(r#"{"text":"What is in this proposal?","files":["/home/me/proposal.pdf"]}"#).local().person(),
    OpInfo::read("follow", "How far the AI is in a place: state idle, running, done, stopped or failed; what it did; its last words; the talk so far").args("{ place?: string }").local().quiet(),
    OpInfo::write("stop", "Stop the AI in a place. What it did stays").args("{ place?: string }").local(),
    OpInfo::write("forget", "Forget the talk of a place, to start with something new").args("{ place?: string }").local(),
];

/// The place of a question that belongs to no page.
const ANYWHERE: &str = "ask";
const SYSTEM: &str = "You help a Control4 dealer inside the program Composer. He is no programmer: answer in short plain words, the answer first, no jargon. \
Say when you do not know something, and never make up a model, a price or a setting. When you have tools, they show the system that is open now: look there before you say anything about it.";

/// Runs one op.
pub async fn dispatch(op: &str, args: Value, ctx: &Ctx) -> AreaResult {
    let a = Args::new(args);
    let place = a.opt_str("place")?.map(str::trim).filter(|p| !p.is_empty()).unwrap_or(ANYWHERE);
    let ai = || Ai::parse(a.str("ai")?).ok_or_else(|| AreaError::not_found("There is no such AI here. Known are claude, codex and gemini."));
    match op {
        "list" => list(ctx, a.bool_or("again", false)?).await,
        "choose" => {
            who::choose(ctx, if a.str("ai")?.trim().is_empty() { None } else { Some(ai()?) })?;
            list(ctx, false).await
        }
        "sign_in" => who::sign_in(ai()?),
        "ask" => {
            let mut ask = Ask::new(place, "answers a question", a.str("text")?);
            ask.system = SYSTEM.into();
            ask.more = a.bool_or("more", false)?;
            ask.files = a.get("files").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(files::expand).collect::<Vec<PathBuf>>();
            if a.bool_or("system", false)? {
                // The same way in that an AI outside has: the window decides what it may do.
                ask.tools = Tools::Program { name: "composer".into(), args: vec!["--mcp".into()], tools: vec![] };
            }
            start(ctx, ask).await
        }
        "follow" => Ok(follow(place)),
        "stop" => Ok(json!({ "stopping": stop(place) })),
        "forget" => {
            forget(place)?;
            Ok(follow(place))
        }
        _ => Err(AreaError::unknown_op(KEY, op)),
    }
}
