//! The stdio transport: one JSON-RPC message per line in, one per line out.
//!
//! Requests run side by side, so a slow tool never blocks `ping` or the next call, and
//! `notifications/cancelled` stops the request it names. Director calls are still sent one
//! at a time in order by `c4-core`. When the input ends, the requests already running are
//! finished and answered first.

use crate::protocol::{is_request, parse_error};
use crate::Server;
use c4_ctx::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinSet};

/// Serve MCP on a pair of streams until the input ends.
pub async fn serve<R, W>(server: Arc<Server>, reader: R, mut writer: W)
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    // This caller, for "which AI is connected and what did it do last".
    let server = Arc::new(server.for_client());
    let _left = Left(server.clone());
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let writing = tokio::spawn(async move {
        while let Some(mut line) = rx.recv().await {
            line.push('\n');
            if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
                break;
            }
        }
    });

    let running: Arc<Mutex<HashMap<String, AbortHandle>>> = Arc::default();
    let mut tasks = JoinSet::new();
    let mut lines = reader.lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        while tasks.try_join_next().is_some() {}
        let msg = match serde_json::from_str::<Value>(line) {
            Ok(m) => m,
            Err(e) => {
                let _ = tx.send(parse_error(&e).to_string());
                continue;
            }
        };
        if msg.get("method").and_then(Value::as_str) == Some("notifications/cancelled") {
            if let Some(id) = msg.pointer("/params/requestId") {
                if let Some(handle) = running.lock().unwrap().remove(&id.to_string()) {
                    tracing::info!(request = %id, "canceled by the client");
                    handle.abort();
                }
            }
            continue;
        }
        // Anything that is not a single tool call is quick: answer it in order.
        let is_call = is_request(&msg) && msg.get("method").and_then(Value::as_str) == Some("tools/call");
        if !is_call {
            if let Some(reply) = server.handle(&msg).await {
                let _ = tx.send(reply.to_string());
            }
            continue;
        }
        let key = msg["id"].to_string();
        let (server, tx, running2) = (server.clone(), tx.clone(), running.clone());
        let key2 = key.clone();
        // The map is locked across the spawn, so the task cannot remove its entry before
        // the entry exists.
        let mut map = running.lock().unwrap();
        let handle = tasks.spawn(async move {
            let reply = server.handle(&msg).await;
            running2.lock().unwrap().remove(&key2);
            if let Some(reply) = reply {
                let _ = tx.send(reply.to_string());
            }
        });
        map.insert(key, handle);
        drop(map);
    }
    // Input closed: let what is running finish and be answered.
    while tasks.join_next().await.is_some() {}
    drop(tx);
    let _ = writing.await;
}

/// Says that the caller is gone, also when the serving is stopped halfway.
struct Left(Arc<Server>);
impl Drop for Left {
    fn drop(&mut self) {
        self.0.client_left();
    }
}

/// [`serve`] for a stream that is owned, to run as a task.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) async fn serve_owned<R, W>(server: Arc<Server>, reader: R, writer: W)
where
    R: AsyncBufRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    serve(server, reader, writer).await
}
