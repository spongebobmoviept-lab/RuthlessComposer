//! The JSON API: health, session control, and the dispatch to the areas.

use crate::areas;
use crate::AppState;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use c4_ctx::c4_core::Identity;
use c4_ctx::{json, AreaError, Value};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::time::Duration;

/// Success: `{ "ok": true, "data": .. }`.
fn ok(data: Value) -> Response {
    Json(json!({ "ok": true, "data": data })).into_response()
}

/// Failure: the HTTP status of the error and
/// `{ "ok": false, "error": { "code", "message", "status", "area"?, "op"?, "detail"? } }`.
fn fail(err: AreaError, area: Option<&str>, op: Option<&str>) -> Response {
    let status = StatusCode::from_u16(err.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut body = json!({ "code": err.code, "message": err.message, "status": err.status });
    if let Some(a) = area {
        body["area"] = json!(a);
    }
    if let Some(o) = op {
        body["op"] = json!(o);
    }
    if let Some(d) = err.detail {
        body["detail"] = d;
    }
    (status, Json(json!({ "ok": false, "error": body }))).into_response()
}

fn parse_body(body: &Bytes) -> Result<Value, AreaError> {
    if body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(body).map_err(|e| AreaError::bad_request(format!("The request body is not JSON: {e}")))
}

/// `GET /api/health`
pub async fn health(State(app): State<AppState>) -> Response {
    let status = app.ctx.status();
    Json(json!({
        "ok": true,
        "name": "c4d",
        "version": env!("CARGO_PKG_VERSION"),
        "areas": areas::enabled().iter().map(|a| a.key).collect::<Vec<_>>(),
        "state": status["state"],
        "uptime_ms": status["uptime_ms"],
    }))
    .into_response()
}

/// `GET /api/status`
pub async fn status(State(app): State<AppState>) -> Response {
    ok(app.ctx.status())
}

/// `GET /api/areas`
pub async fn list_areas() -> Response {
    ok(json!({
        "all": areas::ALL_KEYS,
        "enabled": areas::enabled(),
    }))
}

/// `GET /api/directors`: the Directors this c4d knows. Today that is the configured one.
pub async fn directors(State(app): State<AppState>) -> Response {
    let s = app.ctx.status();
    let mut list = Vec::new();
    if let Some(host) = s["host"].as_str() {
        list.push(json!({
            "host": host,
            "port": s["port"],
            "current": s["state"] == "connected",
            "name": s["director"]["name"],
            "version": s["director"]["version"],
        }));
    }
    ok(json!({ "directors": list, "has_identity": s["has_identity"] }))
}

#[derive(Debug, Default, Deserialize)]
pub struct ConnectBody {
    host: Option<String>,
    port: Option<u16>,
    /// Paths on the machine c4d runs on. Optional: the configured certificate is the default.
    cert_path: Option<String>,
    key_path: Option<String>,
}

/// `POST /api/connect` with `{ host, port?, cert_path?, key_path? }`, or an empty body to
/// connect to the configured Director again.
pub async fn connect(State(app): State<AppState>, body: Bytes) -> Response {
    let body: ConnectBody = match parse_body(&body).and_then(|v| {
        if v.is_null() {
            Ok(ConnectBody::default())
        } else {
            serde_json::from_value(v).map_err(AreaError::from)
        }
    }) {
        Ok(b) => b,
        Err(e) => return fail(e, None, None),
    };
    let identity = match (body.cert_path, body.key_path) {
        (Some(c), Some(k)) if !c.trim().is_empty() && !k.trim().is_empty() => Some(Identity::new(c, k)),
        (None, None) => None,
        (Some(c), Some(k)) if c.trim().is_empty() && k.trim().is_empty() => None,
        _ => {
            return fail(
                AreaError::bad_request("Give both the certificate path and the key path, or neither."),
                None,
                None,
            )
        }
    };
    let result = match body.host.as_deref().map(str::trim).filter(|h| !h.is_empty()) {
        Some(host) => app.ctx.connect(host, body.port, identity).await,
        None => app.ctx.reconnect().await,
    };
    match result {
        Ok(status) => ok(status),
        Err(e) => fail(e, None, None),
    }
}

/// `POST /api/disconnect`
pub async fn disconnect(State(app): State<AppState>) -> Response {
    ok(app.ctx.disconnect().await)
}

/// `POST /api/<area>/<op>` with a JSON body (or none). Also `GET` for ops that only read,
/// with the query string as the arguments (handy with curl).
pub async fn dispatch(
    State(app): State<AppState>,
    method: Method,
    Path((area, op)): Path<(String, String)>,
    Query(query): Query<BTreeMap<String, String>>,
    _headers: HeaderMap,
    body: Bytes,
) -> Response {
    let args = if method == Method::GET {
        match areas::op_info(&area, &op) {
            Some(info) if info.write => {
                return fail(
                    AreaError::new(405, "method_not_allowed", "This op changes something: use POST."),
                    Some(&area),
                    Some(&op),
                )
            }
            _ => {}
        }
        if query.is_empty() {
            Value::Null
        } else {
            json!(query)
        }
    } else {
        match parse_body(&body) {
            Ok(v) => v,
            Err(e) => return fail(e, Some(&area), Some(&op)),
        }
    };

    // Each call runs in its own task: a panic in one area is an error for that call only.
    let ctx = app.ctx.clone();
    let (a, o) = (area.clone(), op.clone());
    let started = std::time::Instant::now();
    let task = tokio::spawn(async move { areas::dispatch(&a, &o, args, &ctx).await });
    let abort = task.abort_handle();
    let result = match tokio::time::timeout(Duration::from_secs(app.op_timeout_secs), task).await {
        Ok(Ok(result)) => result,
        Ok(Err(join)) if join.is_panic() => {
            tracing::error!(%area, %op, "area op panicked");
            Err(AreaError::internal(format!("The op {area}/{op} crashed (a bug in that area).")))
        }
        Ok(Err(_)) => Err(AreaError::internal(format!("The op {area}/{op} was cancelled."))),
        Err(_) => {
            abort.abort();
            Err(AreaError::new(
                504,
                "timeout",
                format!("The op {area}/{op} did not finish in {} s.", app.op_timeout_secs),
            ))
        }
    };
    let ms = started.elapsed().as_millis() as u64;
    match result {
        Ok(data) => {
            tracing::debug!(%area, %op, ms, "ok");
            ok(data)
        }
        Err(e) => {
            tracing::warn!(%area, %op, ms, code = %e.code, error = %e.message, "failed");
            fail(e, Some(&area), Some(&op))
        }
    }
}

/// Any other `/api/..` path.
pub async fn not_found() -> Response {
    fail(AreaError::not_found("No such API route."), None, None)
}
