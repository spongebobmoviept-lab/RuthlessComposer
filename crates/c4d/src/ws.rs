//! `GET /ws`: every open UI gets every hub message (Director events, session changes,
//! area messages) as one JSON text frame each.

use crate::areas;
use crate::AppState;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use c4_ctx::json;
use tokio::sync::broadcast::error::RecvError;

/// Upgrade to a WebSocket.
pub async fn upgrade(State(app): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| run(app, socket))
}

async fn run(app: AppState, mut socket: WebSocket) {
    let mut hub = app.ctx.hub();
    let hello = json!({
        "type": "hello",
        "name": "hello",
        "data": {
            "status": app.ctx.status(),
            "areas": areas::enabled().iter().map(|a| a.key).collect::<Vec<_>>(),
        },
    });
    if socket.send(Message::Text(hello.to_string().into())).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            msg = hub.recv() => match msg {
                Ok(m) => {
                    let text = serde_json::to_string(&*m).unwrap_or_default();
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                Err(RecvError::Lagged(missed)) => {
                    // The UI fell behind: tell it so it can read again what it shows.
                    let text = json!({ "type": "lagged", "name": "lagged", "data": { "missed": missed } }).to_string();
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        break;
                    }
                }
                Err(RecvError::Closed) => break,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(t))) if t.as_str() == "ping" => {
                    if socket.send(Message::Text("{\"type\":\"pong\",\"name\":\"pong\",\"data\":null}".into())).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            },
        }
    }
}
