//! A scripted stand-in for a Director, speaking c4soap over an in-memory pipe.
#![allow(dead_code)]

use c4_core::{ConnectOptions, Director, FrameBuffer};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

/// What the mock should do with one request.
pub enum Reply {
    /// Send these bytes back (a NUL is appended).
    Send(String),
    /// Send nothing.
    Silent,
    /// Close the connection.
    Hangup,
}

pub struct Mock {
    pub director: Director,
    /// Every request document received, exactly as sent, including the trailing NUL.
    pub sent: Arc<Mutex<Vec<String>>>,
    /// Write side of the mock, for pushing unsolicited documents (events).
    pub push: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
}

pub fn method_of(request: &str) -> String {
    let i = request.find("name=\"").map(|i| i + 6).unwrap_or(0);
    let j = request[i..].find('"').map(|j| i + j).unwrap_or(i);
    request[i..j].to_string()
}

/// The default behaviour: answer every `async="False"` request with a harmless reply that
/// echoes the method name, and stay silent for `async="True"`, like the real Director.
pub fn echo(request: &str) -> Reply {
    if request.contains("async=\"True\"") {
        Reply::Silent
    } else {
        Reply::Send(format!(
            "<c4soap name=\"{}\" result=\"1\">7</c4soap>",
            method_of(request)
        ))
    }
}

pub fn mock() -> Mock {
    mock_with(echo, ConnectOptions::default())
}

pub fn mock_with<F>(mut handler: F, opts: ConnectOptions) -> Mock
where
    F: FnMut(&str) -> Reply + Send + 'static,
{
    let (client, server) = tokio::io::duplex(1 << 20);
    let sent = Arc::new(Mutex::new(Vec::new()));
    let (push, mut push_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    let log = sent.clone();
    tokio::spawn(async move {
        let (mut rd, mut wr): (tokio::io::ReadHalf<DuplexStream>, tokio::io::WriteHalf<DuplexStream>) =
            tokio::io::split(server);
        let mut frames = FrameBuffer::new();
        let mut buf = vec![0u8; 65536];
        loop {
            tokio::select! {
                n = rd.read(&mut buf) => {
                    let n = match n { Ok(0) | Err(_) => break, Ok(n) => n };
                    frames.push(&buf[..n]);
                    while let Some(doc) = frames.next_frame() {
                        let text = String::from_utf8(doc).unwrap();
                        log.lock().unwrap().push(format!("{text}\0"));
                        match handler(&text) {
                            Reply::Send(s) => {
                                let mut b = s.into_bytes();
                                b.push(0);
                                if wr.write_all(&b).await.is_err() { return; }
                            }
                            Reply::Silent => {}
                            Reply::Hangup => { let _ = wr.shutdown().await; return; }
                        }
                    }
                }
                Some(bytes) = push_rx.recv() => {
                    if wr.write_all(&bytes).await.is_err() { return; }
                }
            }
        }
    });
    Mock {
        director: Director::from_stream(client, opts),
        sent,
        push,
    }
}

pub fn quick() -> ConnectOptions {
    ConnectOptions {
        call_timeout: Duration::from_millis(200),
        ..ConnectOptions::default()
    }
}
