//! What `c4-mcp` and `composer --mcp` do with their words: join the open window, or serve by themselves.

use c4_ctx::{json, AiAccess, Ctx};
use crate::http::{router, HttpOptions};
use crate::{Class, Options, Server};
use clap::Parser;
use std::net::{IpAddr, SocketAddr};
use tracing_subscriber::prelude::*;

#[derive(Parser, Debug)]
#[command(
    name = "c4-mcp",
    version,
    about = "MCP server for a Control4 controller (stdio or HTTP)"
)]
struct Cli {
    /// Serve MCP over HTTP on this port (POST /mcp) instead of stdio.
    #[arg(long, value_name = "PORT", env = "C4_MCP_HTTP_PORT")]
    http: Option<u16>,

    /// Address to listen on with --http. Anything but this computer needs --token.
    #[arg(long, default_value = "127.0.0.1", env = "C4_MCP_BIND")]
    bind: IpAddr,

    /// With --http: every request must carry `Authorization: Bearer <token>`.
    #[arg(long, env = "C4_MCP_TOKEN", hide_env_values = true)]
    token: Option<String>,

    /// With --http: an extra browser origin that may call the endpoint. Repeatable.
    #[arg(long, value_name = "ORIGIN")]
    allow_origin: Vec<String>,

    /// Offer only tools that change nothing: no device control, no project edits. Works with a
    /// session of its own, never in the open Composer.
    #[arg(long)]
    read_only: bool,

    /// Let write tools act without `confirm_write: true`. Only for a client that asks the
    /// user itself before every tool call.
    #[arg(long)]
    no_confirm: bool,

    /// Without an open Composer, let the AI control devices and change the project. Without this it
    /// may only look, unless the person chose otherwise in Composer.
    #[arg(long, conflicts_with = "read_only")]
    allow_changes: bool,

    /// Never join the open Composer.
    #[arg(long)]
    no_join: bool,

    /// For Composer itself: carry the lines of an AI it started to the tools of its window.
    #[arg(long, value_name = "FILE", hide = true)]
    door: Option<std::path::PathBuf>,

    /// Say whether a Composer window is open that can be joined, and stop.
    #[arg(long)]
    check: bool,

    /// Put every tool in the client's list, not only the everyday ones.
    #[arg(long)]
    all_tools: bool,

    /// Print the tools (name, class, title) as a table and stop.
    #[arg(long)]
    list_tools: bool,

    /// With --list-tools: print the full MCP tool list as JSON instead.
    #[arg(long)]
    json: bool,
}

/// The whole program an AI starts: `c4-mcp`, and `composer --mcp`, which is the one that is shipped.
/// `args` are the words after the name of the program.
pub fn run(args: Vec<std::ffi::OsString>) -> std::process::ExitCode {
    // On a thread of its own: the first thread of a Windows program has 1 MiB of stack, which the large areas can use up.
    const STACK: usize = 16 << 20;
    let work = move || match tokio::runtime::Builder::new_multi_thread().thread_stack_size(STACK).enable_all().build() {
        Ok(rt) => rt.block_on(serve(args)),
        Err(e) => {
            eprintln!("c4-mcp: {e}");
            1.into()
        }
    };
    match std::thread::Builder::new().name("mcp".into()).stack_size(STACK).spawn(work).map(|t| t.join()) {
        Ok(Ok(code)) => code,
        _ => 1.into(),
    }
}

async fn serve(args: Vec<std::ffi::OsString>) -> std::process::ExitCode {
    // The log of this process (for the log tools), and warnings to stderr.
    tracing_subscriber::registry()
        .with(c4_ctx::log::Layer)
        .with(
            tracing_subscriber::fmt::layer()
                .with_writer(std::io::stderr)
                .with_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env()
                        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
                ),
        )
        .init();
    let cli = Cli::parse_from(std::iter::once("c4-mcp".into()).chain(args));
    if let Some(file) = cli.door {
        let r = c4_ai::door::carry(&file, tokio::io::stdin(), tokio::io::stdout()).await;
        if let Err(e) = &r {
            eprintln!("c4-mcp: {e}");
        }
        // A read of stdin that nobody will answer must not hold the program.
        std::process::exit(r.is_err().into());
    }
    if cli.check {
        let open = crate::join::connect(&crate::join::path()).await.is_some();
        println!("{}", if open { "Composer is open and can be reached." } else { "Composer is not open on this computer." });
        return if open { 0.into() } else { 1.into() };
    }
    let mut opts = Options::from_env();
    opts.read_only |= cli.read_only;
    if cli.no_confirm {
        opts.confirm_writes = false;
    }
    if cli.allow_changes {
        opts.access = Some(AiAccess::Change);
    }
    opts.all_tools |= cli.all_tools;
    let no_join = cli.no_join || opts.read_only;
    if cli.http.is_none() && !cli.list_tools {
        // Join the Composer window that is open (its door is a unix socket on Unix, a named pipe on
        // Windows); open a session of our own only when none is there.
        let pipe = crate::join::Pipe {
            path: (!no_join).then(crate::join::path),
            own: Box::new(move || Server::new(Ctx::from_env(), opts.clone())),
        };
        pipe.run(tokio::io::BufReader::new(tokio::io::stdin()), tokio::io::stdout())
            .await;
        // A read of stdin that nobody will answer must not hold the program.
        std::process::exit(0);
    }
    if cli.list_tools {
        // The whole table, whatever the AI may do now.
        opts.all_tools = true;
        opts.access = Some(AiAccess::Change);
    }
    let ctx = Ctx::from_env();
    if cli.list_tools {
        // A table on paper: the person's switch is about a controller, and none is asked here.
        ctx.force_ai_access(AiAccess::Change);
    }
    let server = Server::new(ctx.clone(), opts);

    if cli.list_tools {
        if cli.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({ "tools": server.tool_list() })).unwrap_or_default()
            );
        } else {
            let mut group = "";
            for t in server.offered_tools() {
                if t.group != group {
                    group = t.group;
                    println!("\n[{group}]");
                }
                println!(
                    "  {:<24} {:<8}{} {}",
                    t.name,
                    t.class.word(),
                    if t.untested_live { " untested-live" } else { "" },
                    t.title
                );
            }
            let n = |c: Class| server.offered_tools().filter(|t| t.class == c).count();
            println!(
                "\n{} tools: {} read, {} local, {} control, {} write",
                server.offered_tools().count(),
                n(Class::Read),
                n(Class::Local),
                n(Class::Control),
                n(Class::Write)
            );
        }
        return std::process::ExitCode::SUCCESS;
    }

    let code = match cli.http {
        None => std::process::ExitCode::SUCCESS,
        Some(port) => {
            if !cli.bind.is_loopback() && cli.token.as_deref().is_none_or(|t| t.trim().len() < 16) {
                eprintln!(
                    "c4-mcp: refusing to listen on {} without --token (at least 16 characters). This server can change a home's control system.",
                    cli.bind
                );
                return std::process::ExitCode::from(2);
            }
            let http = HttpOptions {
                allowed_origins: cli.allow_origin.clone(),
                token: cli
                    .token
                    .clone()
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty()),
            };
            let app = axum::Router::new()
                .route(
                    "/health",
                    axum::routing::get(|| async { axum::Json(json!({ "ok": true, "name": crate::SERVER_NAME })) }),
                )
                .nest("/mcp", router(server, http));
            let addr = SocketAddr::new(cli.bind, port);
            let listener = match tokio::net::TcpListener::bind(addr).await {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("c4-mcp: cannot listen on {addr}: {e}");
                    return std::process::ExitCode::from(1);
                }
            };
            eprintln!("c4-mcp: MCP over HTTP at http://{addr}/mcp");
            let stop = async {
                #[cfg(unix)]
                {
                    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
                    tokio::select! {
                        _ = tokio::signal::ctrl_c() => {}
                        _ = async { match term.as_mut() { Some(t) => { t.recv().await; } None => std::future::pending().await } } => {}
                    }
                }
                #[cfg(windows)]
                { let _ = tokio::signal::ctrl_c().await; }
            };
            match axum::serve(listener, app).with_graceful_shutdown(stop).await {
                Ok(()) => std::process::ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("c4-mcp: the HTTP server stopped: {e}");
                    std::process::ExitCode::from(1)
                }
            }
        }
    };
    // End the session by closing the socket, as c4d and the Python client do.
    ctx.disconnect().await;
    code
}
