//! # c4d
//!
//! The program. One binary that serves the UI and the JSON API over one shared session with
//! a Control4 Director.
//!
//! ```text
//! GET  /api/health            is the server up, which areas are built in
//! GET  /api/status            the Director session
//! GET  /api/areas             every area and its ops
//! GET  /api/directors         the Directors this server knows
//! POST /api/connect           { host, port?, cert_path?, key_path? }  (empty body: reconnect)
//! POST /api/disconnect
//! POST /api/<area>/<op>       JSON body -> the area crate's dispatch(op, args, ctx)
//! GET  /ws                    WebSocket: Director events, session changes, area messages
//! GET  /*                     the UI
//! ```

mod api;
mod areas;
mod ui;
mod ws;

use axum::extract::{Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::Router;
use c4_ctx::c4_core::{Identity, DIRECTOR_PORT};
use c4_ctx::{Ctx, CtxConfig, Target};
use clap::Parser;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tower_http::cors::{AllowOrigin, CorsLayer};

/// Native Composer replacement: the server.
#[derive(Debug, Parser)]
#[command(name = "c4d", version, about)]
struct Cli {
    /// Address to listen on. Keep it on this machine unless you know why not.
    #[arg(long, env = "C4D_BIND", default_value = "127.0.0.1")]
    bind: String,

    /// Port to listen on.
    #[arg(long, short, env = "C4D_PORT", default_value_t = 8800)]
    port: u16,

    /// Director host name or address. Without it the UI starts on the connect screen.
    #[arg(long, env = "C4_HOST")]
    host: Option<String>,

    /// Director port.
    #[arg(long, env = "C4_PORT", default_value_t = DIRECTOR_PORT)]
    director_port: u16,

    /// Path of the client certificate (PEM). The file is only read when connecting.
    #[arg(long, env = "C4_CERT", hide_env_values = true)]
    cert: Option<PathBuf>,

    /// Path of the client key (PEM). The file is only read when connecting.
    #[arg(long, env = "C4_KEY", hide_env_values = true)]
    key: Option<PathBuf>,

    /// The UI is served by the Vite dev server at this URL (for example
    /// http://127.0.0.1:5173): allow it to call the API and send browsers there.
    #[arg(long, env = "C4D_UI_DEV", value_name = "URL")]
    ui_dev: Option<String>,

    /// Serve the UI from this folder instead of the copy inside the binary.
    #[arg(long, env = "C4D_UI_DIR", value_name = "DIR")]
    ui_dir: Option<PathBuf>,

    /// Do not connect to the Director until the UI asks for it.
    #[arg(long)]
    no_auto_connect: bool,

    /// How long one read of the project item tree is reused, in milliseconds.
    #[arg(long, env = "C4D_ITEMS_TTL_MS", default_value_t = 60_000)]
    items_ttl_ms: u64,

    /// Longest time one area op may run, in seconds.
    #[arg(long, env = "C4D_OP_TIMEOUT_SECS", default_value_t = 120)]
    op_timeout_secs: u64,

    /// Extra origins allowed to call the API (repeatable), for example tauri://localhost.
    #[arg(long = "allow-origin", value_name = "ORIGIN")]
    allow_origins: Vec<String>,

    /// Stop when standard input closes. The desktop window starts c4d with a pipe on its
    /// standard input, so c4d never outlives it, however the window ends.
    #[arg(long)]
    exit_with_parent: bool,
}

/// Shared by every handler.
#[derive(Clone)]
pub struct AppState {
    /// The context the areas get.
    pub ctx: Ctx,
    /// Longest time one area op may run.
    pub op_timeout_secs: u64,
    /// Origins other than our own that may call the API.
    pub allowed_origins: Arc<Vec<String>>,
}

fn origin_variants(url: &str) -> Vec<String> {
    let url = url.trim_end_matches('/').to_string();
    let mut out = vec![url.clone()];
    if url.contains("://127.0.0.1") {
        out.push(url.replace("://127.0.0.1", "://localhost"));
    } else if url.contains("://localhost") {
        out.push(url.replace("://localhost", "://127.0.0.1"));
    }
    out
}

/// A page from another site must not be able to drive the controller through the user's
/// browser: a request that carries an `Origin` is only served when that origin is our own
/// address or one that was allowed on the command line.
async fn check_origin(State(app): State<AppState>, req: Request, next: Next) -> Response {
    let origin = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if let Some(origin) = origin {
        let host = req.headers().get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
        let same = origin
            .split_once("://")
            .map(|(_, rest)| rest == host)
            .unwrap_or(false);
        if !same && !app.allowed_origins.iter().any(|o| o == origin) {
            tracing::warn!(%origin, "request from a foreign origin refused");
            return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
        }
    }
    next.run(req).await
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let identity = match (&cli.cert, &cli.key) {
        (Some(c), Some(k)) => Some(Identity::new(c, k)),
        (None, None) => None,
        _ => {
            eprintln!("c4d: give both --cert and --key (or C4_CERT and C4_KEY), or neither");
            std::process::exit(2);
        }
    };
    let host = cli.host.as_deref().map(str::trim).filter(|h| !h.is_empty());
    let target = match (host, &identity) {
        (Some(host), Some(identity)) => Some(Target {
            host: host.to_string(),
            port: cli.director_port,
            identity: identity.clone(),
        }),
        (Some(_), None) => {
            eprintln!("c4d: a Director host was given but no client certificate (C4_CERT, C4_KEY)");
            std::process::exit(2);
        }
        _ => None,
    };
    let ctx = Ctx::new(CtxConfig {
        target,
        default_identity: identity,
        auto_connect: !cli.no_auto_connect,
        items_ttl: Duration::from_millis(cli.items_ttl_ms),
        ..CtxConfig::default()
    });

    let mut allowed: Vec<String> = cli.allow_origins.iter().flat_map(|o| origin_variants(o)).collect();
    if let Some(dev) = &cli.ui_dev {
        allowed.extend(origin_variants(dev));
    }
    let app = AppState {
        ctx: ctx.clone(),
        op_timeout_secs: cli.op_timeout_secs.max(1),
        allowed_origins: Arc::new(allowed.clone()),
    };

    let ui_source = match (&cli.ui_dev, &cli.ui_dir) {
        (Some(url), _) => ui::UiSource::Dev(url.clone()),
        (None, Some(dir)) => ui::UiSource::Dir(dir.clone()),
        (None, None) => ui::UiSource::Embedded,
    };

    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(
            allowed.iter().filter_map(|o| HeaderValue::from_str(o).ok()),
        ))
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers([header::CONTENT_TYPE]);

    let api = Router::new()
        .route("/health", get(api::health))
        .route("/status", get(api::status))
        .route("/areas", get(api::list_areas))
        .route("/directors", get(api::directors))
        .route("/connect", post(api::connect))
        .route("/disconnect", post(api::disconnect))
        .route("/{area}/{op}", get(api::dispatch).post(api::dispatch))
        .fallback(any(api::not_found));

    let router = Router::new()
        .nest("/api", api)
        .route("/ws", get(ws::upgrade))
        .with_state(app.clone())
        .fallback_service(get(ui::serve).with_state(Arc::new(ui_source.clone())))
        .layer(middleware::from_fn_with_state(app.clone(), check_origin))
        .layer(cors);

    let addr: SocketAddr = match format!("{}:{}", cli.bind, cli.port).parse() {
        Ok(a) => a,
        Err(_) => {
            eprintln!("c4d: '{}' is not an address to listen on", cli.bind);
            std::process::exit(2);
        }
    };
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("c4d: cannot listen on {addr}: {e}");
            std::process::exit(1);
        }
    };
    let keys: Vec<&str> = areas::enabled().iter().map(|a| a.key).collect();
    tracing::info!("c4d listening on http://{addr}  areas: {}", keys.join(", "));
    match &ui_source {
        ui::UiSource::Embedded => tracing::info!("UI: built in"),
        ui::UiSource::Dir(d) => tracing::info!("UI: folder {}", d.display()),
        ui::UiSource::Dev(u) => tracing::info!("UI: dev server {u}"),
    }
    if ctx.status()["configured"] == false {
        tracing::info!("no Director configured: the UI starts on the connect screen");
    }

    let served = axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal(cli.exit_with_parent))
        .await;
    ctx.disconnect().await;
    if let Err(e) = served {
        eprintln!("c4d: server error: {e}");
        std::process::exit(1);
    }
}

async fn stdin_closed() {
    use tokio::io::AsyncReadExt;
    let mut stdin = tokio::io::stdin();
    let mut buf = [0u8; 256];
    loop {
        match stdin.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

async fn shutdown_signal(exit_with_parent: bool) {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    let parent_gone = async {
        if exit_with_parent {
            stdin_closed().await
        } else {
            std::future::pending::<()>().await
        }
    };
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
        _ = parent_gone => {},
    }
    tracing::info!("shutting down");
}
