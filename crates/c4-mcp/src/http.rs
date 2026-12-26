//! The streamable HTTP transport: `POST <mount>` with one JSON-RPC message (or a batch),
//! answered as `application/json`.
//!
//! [`router`] returns an axum `Router` whose root is the MCP endpoint, so a program that
//! already has an HTTP server mounts it with one line:
//!
//! ```ignore
//! let mcp = c4_mcp::Server::new(ctx.clone(), c4_mcp::Options::from_env());
//! let app = app.nest("/mcp", c4_mcp::http::router(mcp, c4_mcp::http::HttpOptions::default()));
//! ```
//!
//! Rules it keeps:
//! - a browser page of another site cannot call it: a request with an `Origin` that is not
//!   this computer (or one of `allowed_origins`) is refused with 403;
//! - with a `token` set, every request needs `Authorization: Bearer <token>`;
//! - the server never opens a stream of its own, so `GET` answers 405.

use crate::protocol::{is_request, SUPPORTED_PROTOCOLS};
use crate::Server;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;
use c4_ctx::{json, Value};
use std::sync::Arc;

/// Settings of the HTTP transport.
#[derive(Debug, Clone, Default)]
pub struct HttpOptions {
    /// Extra origins (`https://example.test`) a browser may call from. This computer
    /// (`localhost`, `127.0.0.1`, `[::1]`) is always allowed.
    pub allowed_origins: Vec<String>,
    /// When set, every request must carry `Authorization: Bearer <token>`.
    pub token: Option<String>,
}

#[derive(Clone)]
struct HttpState {
    server: Arc<Server>,
    opts: Arc<HttpOptions>,
}

/// The MCP endpoint as a router: `POST /` (messages), `GET /` (405), `DELETE /` (end of a
/// session; nothing is kept per session, so it only answers 200).
pub fn router(server: Arc<Server>, opts: HttpOptions) -> Router {
    Router::new()
        .route("/", post(on_post).get(on_get).delete(on_delete))
        .with_state(HttpState {
            server,
            opts: Arc::new(opts),
        })
}

fn refuse(status: StatusCode, message: &str) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32000, "message": message } }).to_string(),
    )
        .into_response()
}

/// True when the origin is this computer or on the list.
fn origin_allowed(origin: &str, allowed: &[String]) -> bool {
    if allowed.iter().any(|a| a.trim_end_matches('/').eq_ignore_ascii_case(origin)) {
        return true;
    }
    let rest = match origin.split_once("://") {
        Some((scheme, rest)) if scheme == "http" || scheme == "https" => rest,
        _ => return false,
    };
    let host = if let Some(v6) = rest.strip_prefix('[') {
        v6.split(']').next().unwrap_or("")
    } else {
        rest.split(':').next().unwrap_or("")
    };
    matches!(host.to_ascii_lowercase().as_str(), "localhost" | "127.0.0.1" | "::1")
}

/// Compare two secrets without stopping at the first different byte.
fn same_secret(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn guard(state: &HttpState, headers: &HeaderMap) -> Result<(), Response> {
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        if !origin_allowed(origin, &state.opts.allowed_origins) {
            return Err(refuse(StatusCode::FORBIDDEN, "This origin may not call the MCP endpoint."));
        }
    }
    if let Some(token) = &state.opts.token {
        let given = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or("");
        if !same_secret(given.trim(), token) {
            return Err(refuse(StatusCode::UNAUTHORIZED, "A valid bearer token is needed."));
        }
    }
    if let Some(v) = headers.get("mcp-protocol-version").and_then(|v| v.to_str().ok()) {
        if !SUPPORTED_PROTOCOLS.contains(&v) {
            return Err(refuse(StatusCode::BAD_REQUEST, "Unsupported MCP-Protocol-Version."));
        }
    }
    Ok(())
}

async fn on_post(State(state): State<HttpState>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(r) = guard(&state, &headers) {
        return r;
    }
    let msg: Value = match serde_json::from_slice(&body) {
        Ok(m) => m,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                [(header::CONTENT_TYPE, "application/json")],
                crate::protocol::parse_error(&e).to_string(),
            )
                .into_response()
        }
    };
    let starts_session = match &msg {
        Value::Array(b) => b.iter().any(|m| m["method"] == "initialize"),
        m => m["method"] == "initialize",
    };
    let wants_reply = match &msg {
        Value::Array(b) => b.iter().any(is_request),
        m => is_request(m) || !m.is_object() || m.get("method").is_none() && m.get("result").is_none() && m.get("error").is_none(),
    };
    // The work runs in its own task: a client that hangs up does not cut a write in half
    // between the change and its read-back.
    let server = state.server.clone();
    let reply = match tokio::spawn(async move { server.handle(&msg).await }).await {
        Ok(r) => r,
        Err(_) => return refuse(StatusCode::INTERNAL_SERVER_ERROR, "The request failed inside the server."),
    };
    match reply {
        Some(reply) if wants_reply => {
            let mut res = (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/json")],
                reply.to_string(),
            )
                .into_response();
            if starts_session {
                if let Ok(v) = HeaderValue::from_str(&uuid::Uuid::new_v4().to_string()) {
                    res.headers_mut().insert("mcp-session-id", v);
                }
            }
            res
        }
        _ => StatusCode::ACCEPTED.into_response(),
    }
}

async fn on_get(State(state): State<HttpState>, headers: HeaderMap) -> Response {
    if let Err(r) = guard(&state, &headers) {
        return r;
    }
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST, DELETE")],
        "This MCP server answers on POST. It does not open a stream of its own.",
    )
        .into_response()
}

async fn on_delete(State(state): State<HttpState>, headers: HeaderMap) -> Response {
    if let Err(r) = guard(&state, &headers) {
        return r;
    }
    StatusCode::OK.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer_or_listed_origins() {
        let none: Vec<String> = Vec::new();
        assert!(origin_allowed("http://localhost:5212", &none));
        assert!(origin_allowed("http://127.0.0.1:8812", &none));
        assert!(origin_allowed("http://[::1]:8812", &none));
        assert!(!origin_allowed("https://example.test", &none));
        assert!(!origin_allowed("http://localhost.example.test", &none));
        assert!(!origin_allowed("null", &none));
        assert!(origin_allowed("https://example.test", &["https://example.test/".to_string()]));
    }

    #[test]
    fn secrets_compare_whole() {
        assert!(same_secret("abc", "abc"));
        assert!(!same_secret("abc", "abd"));
        assert!(!same_secret("abc", "abcd"));
    }
}
