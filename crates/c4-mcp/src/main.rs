//! `c4-mcp`: the MCP server as a program.
//!
//! ```text
//! c4-mcp                      MCP over stdio (what an MCP client starts). Joins the Composer that is
//!                             open on this computer; opens a session of its own only when none is
//! c4-mcp --allow-changes      on its own, let the AI change things (in the open Composer the person's
//!                             switch decides)
//! c4-mcp --http 8812          MCP over HTTP at http://127.0.0.1:8812/mcp
//! c4-mcp --list-tools         print the tool table and stop (no controller needed)
//! ```
//!
//! The controller and the client certificate come from the environment, the same as c4d:
//! `C4_HOST`, `C4_PORT`, `C4_CERT`, `C4_KEY`. Logs go to stderr; stdout carries only
//! protocol messages.

fn main() -> std::process::ExitCode {
    // The tools of an AI that writes a plan for this program: a pipe, and no controller.
    #[cfg(feature = "area-plan")]
    if std::env::args().nth(1).as_deref() == Some(c4_area_plan::tools::FLAG) {
        return if c4_area_plan::tools::serve(std::env::args().nth(2)).is_ok() { 0.into() } else { 1.into() };
    }
    c4_mcp::cli::run(std::env::args_os().skip(1).collect())
}
