//! Error type for the crate.

use std::fmt;

/// Everything that can go wrong talking to a Director.
#[derive(Debug)]
pub enum Error {
    /// Socket-level failure (connect, read, write).
    Io(std::io::Error),
    /// TLS setup or handshake failure, including a client certificate or key that will not load.
    Tls(String),
    /// No reply arrived in time. The request may still have been carried out.
    Timeout {
        /// The method that was called.
        method: String,
    },
    /// This device did not answer a moment ago, so it was not asked again. Only for reads.
    Quiet {
        /// The item that is silent.
        id: i64,
        /// When it is asked again.
        seconds: u64,
    },
    /// The connection is closed (or closed while the call was waiting).
    Closed(String),
    /// A reply could not be parsed as XML. The raw document is kept.
    Xml {
        /// What the parser said.
        message: String,
        /// The document as received.
        raw: String,
    },
    /// The Director answered with a fault or an `<error>`. Only produced by
    /// [`Response::check`](crate::Response::check); a plain `call` hands the reply back as is.
    Fault {
        /// The method that was called.
        method: String,
        /// The Director's error text.
        message: String,
    },
    /// A bad argument or missing environment variable on our side.
    Invalid(String),
    /// The operation is known not to exist on the Director; nothing was sent.
    Unsupported(String),
    /// This system is marked look only and the call would change something; nothing was sent.
    ReadOnly {
        /// The call that was refused.
        call: String,
    },
    /// A practice run reached its first change; nothing was sent.
    Practice {
        /// The call that was held back.
        call: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "network error: {e}"),
            Error::Tls(m) => write!(f, "TLS error: {m}"),
            Error::Timeout { method } => write!(f, "no reply to {method} in time"),
            Error::Quiet { id, seconds } => write!(f, "item {id} did not answer a moment ago and is asked again in {seconds} seconds at the earliest"),
            Error::Closed(m) => write!(f, "connection closed: {m}"),
            Error::Xml { message, .. } => write!(f, "reply is not valid XML: {message}"),
            Error::Fault { method, message } => write!(f, "Director refused {method}: {message}"),
            Error::Invalid(m) => write!(f, "{m}"),
            Error::Unsupported(m) => write!(f, "not available: {m}"),
            Error::ReadOnly { call } => write!(f, "this system is marked look only, so {call} was not sent"),
            Error::Practice { call } => write!(f, "practice run: {call} was not sent"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<openssl::error::ErrorStack> for Error {
    fn from(e: openssl::error::ErrorStack) -> Self {
        Error::Tls(e.to_string())
    }
}

impl From<openssl::ssl::Error> for Error {
    fn from(e: openssl::ssl::Error) -> Self {
        Error::Tls(e.to_string())
    }
}

/// `Result` with this crate's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;
