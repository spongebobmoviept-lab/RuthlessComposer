//! The error every area op returns. c4d turns it into the HTTP status and the JSON body.

use serde::Serialize;
use serde_json::Value;
use std::fmt;

/// An error with an HTTP status, a stable machine code and a message a person can read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AreaError {
    /// HTTP status c4d answers with.
    pub status: u16,
    /// Stable code for the UI to switch on (`bad_request`, `not_found`, `unknown_op`,
    /// `not_connected`, `director_fault`, `director_unreachable`, `timeout`, `unsupported`,
    /// `conflict`, `not_confirmed`, `read_only`, `practice`, `internal`).
    pub code: String,
    /// Plain words. Shown to the user as is.
    pub message: String,
    /// Optional extra data (for example the raw reply).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Value>,
}

/// `Result` of an area op. The default success type is a JSON value.
pub type AreaResult<T = Value> = Result<T, AreaError>;

impl AreaError {
    /// Any status, code and message.
    pub fn new(status: u16, code: impl Into<String>, message: impl Into<String>) -> AreaError {
        AreaError {
            status,
            code: code.into(),
            message: message.into(),
            detail: None,
        }
    }

    /// 400: the caller sent a bad or missing argument.
    pub fn bad_request(message: impl Into<String>) -> AreaError {
        AreaError::new(400, "bad_request", message)
    }

    /// 404: the thing asked for does not exist.
    pub fn not_found(message: impl Into<String>) -> AreaError {
        AreaError::new(404, "not_found", message)
    }

    /// 404: the area has no op with this name.
    pub fn unknown_op(area: &str, op: &str) -> AreaError {
        AreaError::new(404, "unknown_op", format!("area '{area}' has no op '{op}'"))
    }

    /// 409: there is no session with a Director.
    pub fn not_connected(message: impl Into<String>) -> AreaError {
        AreaError::new(409, "not_connected", message)
    }

    /// 409: the request cannot be done in the current state.
    pub fn conflict(message: impl Into<String>) -> AreaError {
        AreaError::new(409, "conflict", message)
    }

    /// 502: the Director answered with a fault.
    pub fn fault(method: &str, message: impl Into<String>) -> AreaError {
        AreaError::new(
            502,
            "director_fault",
            format!("Director refused {method}: {}", message.into()),
        )
    }

    /// 502: a write was sent but the read-back does not show it. The Director accepts and
    /// ignores what it does not understand, so this is the error to return when the proof
    /// is missing.
    pub fn not_confirmed(message: impl Into<String>) -> AreaError {
        AreaError::new(502, "not_confirmed", message)
    }

    /// 403: the system is marked look only.
    pub fn read_only() -> AreaError {
        AreaError::new(
            403,
            "read_only",
            "Nothing was changed: this system is marked look only. A person can lift that in the program: \"Look only\" at the bottom of the window, or File > Look only.",
        )
    }

    /// The same, for a system that is look only because this program was not tested with its version yet.
    pub fn untested(version: &str) -> AreaError {
        AreaError::new(
            403,
            "read_only",
            format!("Nothing was changed: this program was not tested with Control4 {version} yet, so this system is open in look only. A person can allow changes: \"Look only\" at the bottom of the window, or File > Look only."),
        )
    }

    /// 501: known not to be possible (yet).
    pub fn unsupported(message: impl Into<String>) -> AreaError {
        AreaError::new(501, "unsupported", message)
    }

    /// 500: a bug on our side.
    pub fn internal(message: impl Into<String>) -> AreaError {
        AreaError::new(500, "internal", message)
    }

    /// Attach extra data.
    pub fn with_detail(mut self, detail: Value) -> AreaError {
        self.detail = Some(detail);
        self
    }
}

impl fmt::Display for AreaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AreaError {}

impl From<c4_core::Error> for AreaError {
    fn from(e: c4_core::Error) -> AreaError {
        use c4_core::Error as E;
        let message = e.to_string();
        match e {
            E::Io(_) | E::Tls(_) | E::Closed(_) => AreaError::new(502, "director_unreachable", message),
            E::Timeout { .. } => AreaError::new(504, "timeout", message),
            E::Quiet { seconds, .. } => AreaError::new(504, "quiet", format!("This device did not answer a moment ago. It is asked again in {seconds} seconds at the earliest.")),
            E::Xml { .. } => AreaError::new(502, "bad_reply", message),
            E::Fault { .. } => AreaError::new(502, "director_fault", message),
            E::Invalid(_) => AreaError::new(400, "bad_request", message),
            E::Unsupported(_) => AreaError::new(501, "unsupported", message),
            E::ReadOnly { .. } => AreaError::read_only(),
            E::Practice { .. } => AreaError::new(409, "practice", message),
        }
    }
}

impl From<serde_json::Error> for AreaError {
    fn from(e: serde_json::Error) -> AreaError {
        AreaError::bad_request(format!("bad JSON: {e}"))
    }
}

impl From<std::io::Error> for AreaError {
    fn from(e: std::io::Error) -> AreaError {
        AreaError::internal(format!("file error: {e}"))
    }
}
