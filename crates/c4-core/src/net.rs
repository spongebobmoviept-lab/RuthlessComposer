//! Streams and dialers: how a higher layer says "open me a connection to that service"
//! without caring whether it is TLS on the LAN, a plain loopback port, or a relay tunnel.

use crate::director::{tls_dial, ConnectOptions, Identity};
use crate::error::{Error, Result};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;

/// Any byte stream a protocol can run on.
pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// An owned, type-erased stream.
pub type BoxStream = Box<dyn Stream>;

/// A connection that says at once what it got. The Director sends some answers in two pieces and holds the second one
/// back until we have said that the first one came, which takes a computer 40 ms or more when it is left alone. A house
/// with 40 rooms asks 80 such questions. Only Linux can be told; elsewhere nothing changes.
pub(crate) struct Prompt(pub TcpStream);

impl AsyncRead for Prompt {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let r = Pin::new(&mut self.0).poll_read(cx, buf);
        #[cfg(target_os = "linux")]
        if r.is_ready() {
            let _ = self.0.set_quickack(true);
        }
        r
    }
}

impl AsyncWrite for Prompt {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

/// The future a [`Dialer`] returns.
pub type DialFuture = Pin<Box<dyn Future<Output = Result<BoxStream>> + Send>>;

/// Opens one new connection to a fixed place each time it is called.
#[derive(Clone)]
pub struct Dialer {
    label: Arc<str>,
    dial: Arc<dyn Fn() -> DialFuture + Send + Sync>,
}

impl std::fmt::Debug for Dialer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dialer({})", self.label)
    }
}

impl Dialer {
    /// A dialer from a closure. `label` is for display (`"192.0.2.10:5021"`, `"relay"`).
    pub fn new<F, Fut>(label: &str, f: F) -> Dialer
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<BoxStream>> + Send + 'static,
    {
        Dialer {
            label: label.into(),
            dial: Arc::new(move || Box::pin(f())),
        }
    }

    /// TLS to `host:port` with the client certificate and no server-certificate check,
    /// the way [`Director::connect_with`](crate::Director::connect_with) connects.
    pub fn tls(host: &str, port: u16, identity: &Identity, opts: &ConnectOptions) -> Dialer {
        let (h, id, o) = (host.to_string(), identity.clone(), opts.clone());
        Dialer::new(&format!("{host}:{port}"), move || {
            let (h, id, o) = (h.clone(), id.clone(), o.clone());
            async move { Ok(Box::new(tls_dial(&h, port, &id, &o).await?) as BoxStream) }
        })
    }

    /// Plain TCP to `host:port` (a loopback forward of a tunnel).
    pub fn tcp(host: &str, port: u16, connect_timeout: std::time::Duration) -> Dialer {
        let h = host.to_string();
        Dialer::new(&format!("{host}:{port}"), move || {
            let h = h.clone();
            async move {
                let tcp = tokio::time::timeout(connect_timeout, TcpStream::connect((h.as_str(), port)))
                    .await
                    .map_err(|_| Error::Timeout {
                        method: "connect".to_string(),
                    })??;
                let _ = tcp.set_nodelay(true);
                Ok(Box::new(tcp) as BoxStream)
            }
        })
    }

    /// Open one connection.
    pub async fn dial(&self) -> Result<BoxStream> {
        (self.dial)().await
    }

    /// What this dialer reaches, for display.
    pub fn label(&self) -> &str {
        &self.label
    }
}
