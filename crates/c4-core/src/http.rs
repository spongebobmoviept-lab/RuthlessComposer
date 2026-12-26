//! A small HTTP/1.1 client: one request per connection, over any stream.
//!
//! The controller's own HTTPS service ([`crate::rest`]) and the account service
//! (`crate::cloud`, behind the `cloud` feature) both speak plain HTTP/1.1 with JSON, one
//! request per connection, exactly like the Python engine does with `http.client`. That is
//! all this module does, so the crate needs no HTTP stack: it writes the request, reads the
//! status line and headers, then the body by `Content-Length`, by chunks, or to end of
//! stream.

use crate::error::{Error, Result};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Largest reply body accepted (a driver file is a few megabytes at most).
pub const MAX_BODY: usize = 512 * 1024 * 1024;
/// Largest reply head (status line and headers) accepted.
const MAX_HEAD: usize = 256 * 1024;

/// One HTTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// `GET`, `POST`, `PUT`, ...
    pub method: String,
    /// Path and query, starting with `/`.
    pub path: String,
    /// The `Host` header value (`name` or `name:port`).
    pub host: String,
    /// Extra headers, in the order they are sent.
    pub headers: Vec<(String, String)>,
    /// Body. `Some(vec![])` sends `Content-Length: 0`; `None` sends no length for a `GET`.
    pub body: Option<Vec<u8>>,
}

impl Request {
    /// A request without body or extra headers.
    pub fn new(method: &str, host: &str, path: &str) -> Request {
        Request {
            method: method.to_string(),
            path: path.to_string(),
            host: host.to_string(),
            headers: Vec::new(),
            body: None,
        }
    }

    /// Add a header.
    pub fn header(mut self, name: &str, value: impl Into<String>) -> Request {
        self.headers.push((name.to_string(), value.into()));
        self
    }

    /// Set the body.
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Request {
        self.body = Some(body.into());
        self
    }

    /// The bytes of the request head, the way Python's `http.client` writes it: request
    /// line, `Host`, `Accept-Encoding: identity`, `Content-Length` when there is a body (or
    /// the method usually has one), then the extra headers.
    pub fn head_bytes(&self) -> Vec<u8> {
        let mut s = format!("{} {} HTTP/1.1\r\nHost: {}\r\nAccept-Encoding: identity\r\n", self.method, self.path, self.host);
        let wants_length = matches!(self.method.as_str(), "POST" | "PUT" | "PATCH");
        match &self.body {
            Some(b) => s.push_str(&format!("Content-Length: {}\r\n", b.len())),
            None if wants_length => s.push_str("Content-Length: 0\r\n"),
            None => {}
        }
        for (k, v) in &self.headers {
            // A header value never carries a line break: it would let a value add headers.
            let v: String = v.chars().filter(|c| *c != '\r' && *c != '\n').collect();
            s.push_str(&format!("{k}: {v}\r\n"));
        }
        s.push_str("\r\n");
        s.into_bytes()
    }
}

/// One HTTP reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    /// Status code (200, 403, ...).
    pub status: u16,
    /// Reason phrase as sent.
    pub reason: String,
    /// Headers in the order received; names as sent.
    pub headers: Vec<(String, String)>,
    /// The whole body, chunks already joined.
    pub body: Vec<u8>,
}

impl Reply {
    /// A header by name, case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The body as JSON.
    pub fn json(&self) -> Result<serde_json::Value> {
        serde_json::from_slice(&self.body).map_err(|e| Error::Invalid(format!("the reply is not JSON: {e}")))
    }

    /// The body as text (bad UTF-8 replaced).
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

fn bad(msg: impl Into<String>) -> Error {
    Error::Invalid(format!("bad HTTP reply: {}", msg.into()))
}

struct Reader<'a, S> {
    stream: &'a mut S,
    buf: Vec<u8>,
    pos: usize,
    eof: bool,
}

impl<S: AsyncRead + Unpin> Reader<'_, S> {
    async fn fill(&mut self) -> Result<usize> {
        if self.eof {
            return Ok(0);
        }
        if self.pos > 0 && self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        }
        let mut chunk = [0u8; 16384];
        let n = match self.stream.read(&mut chunk).await {
            Ok(n) => n,
            // A TLS peer that closes without a close message ends the stream; what was
            // promised by Content-Length is checked by the caller.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => 0,
            Err(e) => return Err(Error::Io(e)),
        };
        if n == 0 {
            self.eof = true;
        }
        self.buf.extend_from_slice(&chunk[..n]);
        Ok(n)
    }

    /// One line without its line ending.
    async fn line(&mut self, limit: usize) -> Result<String> {
        loop {
            if let Some(i) = self.buf[self.pos..].iter().position(|b| *b == b'\n') {
                let raw = &self.buf[self.pos..self.pos + i];
                let line = String::from_utf8_lossy(raw).trim_end_matches('\r').to_string();
                self.pos += i + 1;
                return Ok(line);
            }
            if self.buf.len() - self.pos > limit {
                return Err(bad("a header line is too long"));
            }
            if self.fill().await? == 0 {
                return Err(bad("the connection closed inside the headers"));
            }
        }
    }

    async fn exact(&mut self, n: usize, out: &mut Vec<u8>) -> Result<()> {
        let mut left = n;
        while left > 0 {
            if self.pos == self.buf.len() && self.fill().await? == 0 {
                return Err(bad("the connection closed before the whole body arrived"));
            }
            let take = left.min(self.buf.len() - self.pos);
            out.extend_from_slice(&self.buf[self.pos..self.pos + take]);
            self.pos += take;
            left -= take;
        }
        Ok(())
    }

    async fn to_end(&mut self, out: &mut Vec<u8>) -> Result<()> {
        loop {
            out.extend_from_slice(&self.buf[self.pos..]);
            self.pos = self.buf.len();
            if out.len() > MAX_BODY {
                return Err(bad("the body is too large"));
            }
            if self.fill().await? == 0 {
                return Ok(());
            }
        }
    }
}

/// Write `request` to `stream` and read the reply. The stream is not closed here; drop it
/// afterwards (one request per connection). No timeout of its own: see [`send_timeout`].
pub async fn send<S>(stream: &mut S, request: &Request) -> Result<Reply>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    stream.write_all(&request.head_bytes()).await?;
    if let Some(b) = &request.body {
        stream.write_all(b).await?;
    }
    stream.flush().await?;

    let mut rd = Reader {
        stream,
        buf: Vec::with_capacity(16384),
        pos: 0,
        eof: false,
    };
    // Skip any `100 Continue` style interim replies.
    let (status, reason, headers) = loop {
        let status_line = rd.line(MAX_HEAD).await?;
        let mut parts = status_line.splitn(3, ' ');
        let version = parts.next().unwrap_or("");
        if !version.starts_with("HTTP/") {
            return Err(bad("no status line"));
        }
        let status: u16 = parts
            .next()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| bad("no status code"))?;
        let reason = parts.next().unwrap_or("").to_string();
        let mut headers = Vec::new();
        let mut size = 0usize;
        loop {
            let line = rd.line(MAX_HEAD).await?;
            if line.is_empty() {
                break;
            }
            size += line.len();
            if size > MAX_HEAD {
                return Err(bad("the headers are too large"));
            }
            if let Some((k, v)) = line.split_once(':') {
                headers.push((k.trim().to_string(), v.trim().to_string()));
            }
        }
        if !(100..200).contains(&status) {
            break (status, reason, headers);
        }
    };
    let find = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    let mut body = Vec::new();
    let no_body = request.method == "HEAD" || status == 204 || status == 304;
    if no_body {
        // nothing follows
    } else if find("Transfer-Encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked")) {
        loop {
            let line = rd.line(MAX_HEAD).await?;
            let hex = line.split(';').next().unwrap_or("").trim();
            let n = usize::from_str_radix(hex, 16).map_err(|_| bad("a chunk size is not a number"))?;
            if n == 0 {
                // Trailers, then the end.
                while !rd.line(MAX_HEAD).await?.is_empty() {}
                break;
            }
            if body.len() + n > MAX_BODY {
                return Err(bad("the body is too large"));
            }
            rd.exact(n, &mut body).await?;
            rd.line(MAX_HEAD).await?; // the line ending after the chunk
        }
    } else if let Some(len) = find("Content-Length") {
        let n: usize = len.trim().parse().map_err(|_| bad("Content-Length is not a number"))?;
        if n > MAX_BODY {
            return Err(bad("the body is too large"));
        }
        body.reserve(n);
        rd.exact(n, &mut body).await?;
    } else {
        rd.to_end(&mut body).await?;
    }
    Ok(Reply {
        status,
        reason,
        headers,
        body,
    })
}

/// [`send`] with one time limit for the whole exchange.
pub async fn send_timeout<S>(stream: &mut S, request: &Request, timeout: Duration, what: &str) -> Result<Reply>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    tokio::time::timeout(timeout, send(stream, request))
        .await
        .map_err(|_| Error::Timeout {
            method: what.to_string(),
        })?
}

/// Python's `urllib.parse.quote(s)`: everything but letters, digits and `_.-~/` becomes
/// `%XX` (of the UTF-8 bytes).
pub fn quote(s: &str) -> String {
    quote_with(s, b"_.-~/", false)
}

/// Python's `urllib.parse.quote_plus(s)` as `urlencode` uses it: a space becomes `+`, and
/// everything but letters, digits and `_.-~` becomes `%XX`.
pub fn quote_plus(s: &str) -> String {
    quote_with(s, b"_.-~", true)
}

fn quote_with(s: &str, safe: &[u8], plus: bool) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || safe.contains(&b) {
            out.push(b as char);
        } else if plus && b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `key=value&key=value` with both sides passed through [`quote_plus`] (Python's
/// `urlencode`).
pub fn urlencode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", quote_plus(k), quote_plus(v)))
        .collect::<Vec<_>>()
        .join("&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    async fn exchange(reply: &'static [u8], req: Request) -> (Result<Reply>, Vec<u8>) {
        let (mut client, mut server) = duplex(1 << 16);
        let srv = tokio::spawn(async move {
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            // Read the head, then whatever body the head announces.
            loop {
                let n = server.read(&mut buf).await.unwrap();
                got.extend_from_slice(&buf[..n]);
                if let Some(i) = got.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&got[..i]).to_string();
                    let len = head
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .map(|v| v.parse::<usize>().unwrap())
                        .unwrap_or(0);
                    while got.len() < i + 4 + len {
                        let n = server.read(&mut buf).await.unwrap();
                        got.extend_from_slice(&buf[..n]);
                    }
                    break;
                }
            }
            server.write_all(reply).await.unwrap();
            drop(server);
            got
        });
        let r = send(&mut client, &req).await;
        (r, srv.await.unwrap())
    }

    #[tokio::test]
    async fn content_length_body_and_request_bytes() {
        let req = Request::new("POST", "192.0.2.10", "/api/v1/localjwt")
            .header("Accept", "application/json")
            .body(Vec::new());
        let (r, sent) = exchange(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 15\r\n\r\n{\"token\":\"abc\"}EXTRA",
            req,
        )
        .await;
        let r = r.unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.json().unwrap()["token"], "abc");
        assert_eq!(r.header("content-type"), Some("application/json"));
        assert_eq!(
            String::from_utf8(sent).unwrap(),
            "POST /api/v1/localjwt HTTP/1.1\r\nHost: 192.0.2.10\r\nAccept-Encoding: identity\r\nContent-Length: 0\r\nAccept: application/json\r\n\r\n"
        );
    }

    #[tokio::test]
    async fn chunked_body() {
        let (r, _) = exchange(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n6;x=1\r\npedia \r\n0\r\nTrailer: 1\r\n\r\n",
            Request::new("GET", "h", "/"),
        )
        .await;
        assert_eq!(r.unwrap().body, b"Wikipedia ");
    }

    #[tokio::test]
    async fn body_to_end_of_stream_and_get_has_no_length() {
        let (r, sent) = exchange(b"HTTP/1.0 404 Not Found\r\n\r\ngone", Request::new("GET", "h:8443", "/x?y=1")).await;
        let r = r.unwrap();
        assert_eq!((r.status, r.reason.as_str(), r.body.as_slice()), (404, "Not Found", &b"gone"[..]));
        assert_eq!(
            String::from_utf8(sent).unwrap(),
            "GET /x?y=1 HTTP/1.1\r\nHost: h:8443\r\nAccept-Encoding: identity\r\n\r\n"
        );
    }

    #[tokio::test]
    async fn a_short_body_is_an_error_not_a_short_file() {
        let (r, _) = exchange(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc", Request::new("GET", "h", "/")).await;
        assert!(r.is_err());
    }

    #[tokio::test]
    async fn interim_replies_are_skipped_and_garbage_is_refused() {
        let (r, _) = exchange(
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n",
            Request::new("PUT", "h", "/f").body(b"data".to_vec()),
        )
        .await;
        assert_eq!(r.unwrap().status, 201);
        let (r, _) = exchange(b"SSH-2.0-nope\r\n\r\n", Request::new("GET", "h", "/")).await;
        assert!(r.is_err());
    }

    #[test]
    fn header_values_cannot_add_headers() {
        let head = Request::new("GET", "h", "/").header("X", "a\r\nEvil: 1").head_bytes();
        assert!(!String::from_utf8(head).unwrap().contains("\r\nEvil"));
    }

    #[test]
    fn quoting_matches_python() {
        // urllib.parse.quote / quote_plus / urlencode results.
        assert_eq!(quote("Light V2 (new)+x.c4z"), "Light%20V2%20%28new%29%2Bx.c4z");
        assert_eq!(quote("a/b~c_d-e.f"), "a/b~c_d-e.f");
        assert_eq!(quote("é"), "%C3%A9");
        assert_eq!(
            urlencode(&[("query", "{\"isProxy\":false,\"isAgent\":true}")]),
            "query=%7B%22isProxy%22%3Afalse%2C%22isAgent%22%3Atrue%7D"
        );
        assert_eq!(quote_plus("a b/c"), "a+b%2Fc");
    }
}
