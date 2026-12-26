//! How an AI program reaches tools that live in the open window. It starts this program once more, as every AI starts its
//! tools, and that one only carries lines between the AI and a private place in the window ([`carry`]). Only who has the file
//! with the key gets in, and that file is this user's own.

use crate::run::Tool;
use c4_ctx::{json, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

/// `composer --mcp --door FILE`
pub const FLAG: &str = "--door";

/// Open as long as it is kept.
pub struct Door {
    /// What [`carry`] needs.
    pub file: PathBuf,
    /// The AI came in: it has the tools.
    pub came: Arc<std::sync::atomic::AtomicBool>,
    task: JoinHandle<()>,
}
impl Drop for Door {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_file(&self.file);
    }
}

/// A file only this user can read.
pub(crate) fn private(path: &Path, text: &str) -> io::Result<()> {
    let _ = std::fs::remove_file(path);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    io::Write::write_all(&mut o.open(path)?, text.as_bytes())
}

/// Lets an AI use these tools. `file`: where to write how to get in.
pub async fn open(file: PathBuf, tools: Vec<Tool>) -> io::Result<Door> {
    let l = TcpListener::bind(("127.0.0.1", 0)).await?;
    let key = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    private(&file, &json!({ "port": l.local_addr()?.port(), "key": key }).to_string())?;
    let tools = Arc::new(tools);
    let came = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let inside = came.clone();
    let task = tokio::spawn(async move {
        // The ones inside go when the door goes.
        let mut guests = JoinSet::new();
        loop {
            tokio::select! {
                Ok((s, _)) = l.accept() => {
                    let (tools, key, inside) = (tools.clone(), key.clone(), inside.clone());
                    guests.spawn(async move {
                        let (r, w) = s.into_split();
                        let mut r = BufReader::new(r);
                        let mut first = String::new();
                        let said = tokio::time::timeout(std::time::Duration::from_secs(5), tokio::io::AsyncReadExt::take(&mut r, 200).read_line(&mut first)).await;
                        if matches!(said, Ok(Ok(_))) && first.trim() == key {
                            inside.store(true, std::sync::atomic::Ordering::Relaxed);
                            serve(&tools, r, w).await
                        }
                    });
                }
                Some(_) = guests.join_next() => {}
            }
        }
    });
    Ok(Door { file, came, task })
}

/// The process the AI starts: its lines go to the window, the answers come back.
pub async fn carry(file: &Path, from: impl AsyncRead + Unpin, mut to: impl AsyncWrite + Unpin) -> io::Result<()> {
    let v: Value = serde_json::from_slice(&std::fs::read(file)?)?;
    let gone = || io::Error::other("the window that asked is not waiting any more");
    let port = v["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or_else(gone)?;
    let (mut r, mut w) = TcpStream::connect(("127.0.0.1", port)).await.map_err(|_| gone())?.into_split();
    w.write_all(format!("{}\n", v["key"].as_str().unwrap_or("")).as_bytes()).await?;
    let mut from = from;
    let there = async { let r = tokio::io::copy(&mut from, &mut w).await; let _ = w.shutdown().await; r };
    let back = async {
        let mut b = vec![0u8; 16 * 1024];
        loop {
            let n = tokio::io::AsyncReadExt::read(&mut r, &mut b).await?;
            if n == 0 { return Ok::<_, io::Error>(()) }
            to.write_all(&b[..n]).await?;
            to.flush().await?;
        }
    };
    tokio::pin!(there, back);
    tokio::select! {
        r = &mut back => r,
        // The AI has said everything: the answers on their way still go to it.
        _ = &mut there => back.await,
    }
}

/// MCP, one JSON message in a line.
async fn serve(tools: &Arc<Vec<Tool>>, r: impl AsyncRead + Unpin, w: impl AsyncWrite + Unpin + Send + 'static) {
    let w = Arc::new(tokio::sync::Mutex::new(w));
    let mut lines = BufReader::new(r).lines();
    let mut calls = JoinSet::new();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = m.get("id").filter(|i| !i.is_null()).cloned() else { continue };
        let (tools, w) = (tools.clone(), w.clone());
        // Side by side: a slow one does not hold up the others.
        calls.spawn(async move {
            let mut a = match answer(&tools, &m).await {
                Some(r) => json!({ "result": r }),
                None => json!({ "error": { "code": -32601, "message": "There is no such request here." } }),
            };
            (a["jsonrpc"], a["id"]) = (json!("2.0"), id);
            let mut w = w.lock().await;
            let _ = w.write_all(format!("{a}\n").as_bytes()).await;
            let _ = w.flush().await;
        });
        while calls.try_join_next().is_some() {}
    }
    while calls.join_next().await.is_some() {}
}

async fn answer(tools: &[Tool], m: &Value) -> Option<Value> {
    let p = &m["params"];
    Some(match m["method"].as_str()? {
        "initialize" => json!({ "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"), "capabilities": { "tools": {} }, "serverInfo": { "name": "composer", "version": env!("CARGO_PKG_VERSION") } }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools.iter().map(|t| json!({ "name": t.name, "description": t.about, "inputSchema": t.schema })).collect::<Vec<_>>() }),
        "tools/call" => {
            let name = p["name"].as_str().unwrap_or("");
            let (text, bad) = match tools.iter().find(|t| t.name == name) {
                None => (format!("There is no tool \"{name}\"."), true),
                Some(t) => match (t.run)(p["arguments"].clone()).await {
                    Ok(Value::String(s)) => (s, false),
                    Ok(v) => (v.to_string(), false),
                    Err(e) => (e.message, true),
                },
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": bad })
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[tokio::test]
    async fn an_ai_reaches_the_tools_of_the_window_and_nobody_else_does() {
        let d = tempfile::tempdir().unwrap();
        let tool = Tool::new("rooms", "The rooms", json!({ "type": "object" }), |a| async move { if a["bad"] == true { Err(c4_ctx::AreaError::bad_request("No.")) } else { Ok(json!(["Den"])) } });
        let door = open(d.path().join("door.json"), vec![tool]).await.unwrap();
        let ask = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#, "\n", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#, "\n", r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"rooms","arguments":{}}}"#, "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"rooms","arguments":{"bad":true}}}"#, "\n", r#"{"jsonrpc":"2.0","id":5,"method":"resources/list"}"#, "\n");
        let mut out = vec![];
        carry(&door.file, ask.as_bytes(), &mut out).await.unwrap();
        let mut got: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        got.sort_by_key(|v| v["id"].as_i64());
        assert_eq!(got.len(), 5);
        assert_eq!((&got[0]["result"]["protocolVersion"], &got[1]["result"]["tools"][0]["name"]), (&json!("2025-03-26"), &json!("rooms")));
        assert_eq!((&got[2]["result"]["content"][0]["text"], &got[3]["result"]["isError"], &got[4]["error"]["code"]), (&json!("[\"Den\"]"), &json!(true), &json!(-32601)));
        // Without the key nothing is answered.
        let port = serde_json::from_slice::<Value>(&std::fs::read(&door.file).unwrap()).unwrap()["port"].as_u64().unwrap() as u16;
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(format!("guess\n{ask}").as_bytes()).await.unwrap();
        let mut b = vec![];
        let _ = s.read_to_end(&mut b).await;
        assert!(b.is_empty());
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&door.file).unwrap().permissions()) & 0o777, 0o600);
        let file = door.file.clone();
        drop(door);
        assert!(!file.exists() && carry(&file, &b""[..], &mut vec![]).await.is_err());
    }
}
