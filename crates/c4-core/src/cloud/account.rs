//! The account service: sign in, read the account, authorise one controller, ask the
//! relay for an invitation. A port of the `Cloud` class of `engine/c4remote.py`.

use super::json::J;
use super::store::StoredAccount;
use super::{CloudError, CloudResult, API_HOST, DEVICE, REALM, REMOTE_HOST};
use crate::error::{Error, Result};
use crate::http::{self, Reply, Request};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How HTTPS requests leave this process. The real one is [`Https`]; tests put a scripted
/// one in its place, so nothing in the test suite touches the network.
pub trait Transport: Send + Sync {
    /// Send `request` to `host` (port 443) and return the reply, whatever its status.
    fn send<'a>(&'a self, host: &'a str, request: Request) -> Pin<Box<dyn Future<Output = Result<Reply>> + Send + 'a>>;
}

/// HTTPS to the named host on port 443, the server certificate checked against the
/// system's certificate authorities and against the host name. One request per connection.
#[derive(Debug, Clone)]
pub struct Https {
    /// Time limit for one request, connection included.
    pub timeout: Duration,
}

impl Default for Https {
    fn default() -> Self {
        Https {
            timeout: Duration::from_secs(20),
        }
    }
}

impl Transport for Https {
    fn send<'a>(&'a self, host: &'a str, request: Request) -> Pin<Box<dyn Future<Output = Result<Reply>> + Send + 'a>> {
        Box::pin(async move {
            let what = format!("{} {}", request.method, last_segment(&request.path));
            let work = async {
                // Verifies the peer; into_ssl() adds the host-name check and the server name.
                let connector = crate::trust::connector()?;
                let tcp = tokio::net::TcpStream::connect((host, 443)).await?;
                let _ = tcp.set_nodelay(true);
                let ssl = connector.configure()?.into_ssl(host)?;
                let mut stream = tokio_openssl::SslStream::new(ssl, tcp)?;
                Pin::new(&mut stream)
                    .connect()
                    .await
                    .map_err(|e| Error::Tls(format!("handshake with {host} failed: {e}")))?;
                http::send(&mut stream, &request).await
            };
            tokio::time::timeout(self.timeout, work)
                .await
                .map_err(|_| Error::Timeout { method: what })?
        })
    }
}

fn last_segment(path: &str) -> &str {
    path.split('?').next().unwrap_or(path).rsplit('/').next().unwrap_or("")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// 32 random hex digits (Python's `uuid.uuid4().hex`).
pub fn uuid4_hex() -> String {
    let mut b = [0u8; 16];
    // Version 4, variant 1, like uuid4.
    if openssl::rand::rand_bytes(&mut b).is_err() {
        let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        b.copy_from_slice(&t.to_le_bytes());
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A random UUID in the usual dashed form (Python's `str(uuid.uuid4())`).
pub fn uuid4() -> String {
    let h = uuid4_hex();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// One permission of an authorisation.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Permission {
    /// For example `/remote/director`.
    pub permission: String,
    /// Whether the account has it for this controller.
    pub granted: bool,
}

/// The reply to an authorisation request for one controller.
#[derive(Clone, PartialEq, Eq)]
pub struct Authorization {
    /// What the account may do on this controller.
    pub permissions: Vec<Permission>,
    /// The per-controller token. Never log it.
    pub token: String,
    /// How long the token is valid.
    pub valid_seconds: u64,
}

impl std::fmt::Debug for Authorization {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Authorization")
            .field("permissions", &self.permissions)
            .field("token", &"<hidden>")
            .field("valid_seconds", &self.valid_seconds)
            .finish()
    }
}

impl Authorization {
    /// True when `permission` is listed and granted.
    pub fn granted(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p.permission == permission && p.granted)
    }

    /// Remote access needs both `/remote` and `/remote/director`. When either is missing
    /// remote access is switched off for the system on its account, and an invite would
    /// be refused: stop here and tell the user.
    pub fn check_remote(&self) -> CloudResult<()> {
        if self.granted("/remote") && self.granted("/remote/director") {
            Ok(())
        } else {
            Err(CloudError::RemoteAccessOff)
        }
    }
}

/// Where the relay says to connect for the control channel.
#[derive(Clone, PartialEq, Eq)]
pub struct InviteAnswer {
    /// Relay address.
    pub host: String,
    /// Relay port.
    pub port: u16,
    /// 40 hex digits: the key that opens the control channel. Never log it.
    pub link_key: String,
}

impl std::fmt::Debug for InviteAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InviteAnswer")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("link_key", &"<hidden>")
            .finish()
    }
}

/// The account service client. Holds the account token in memory only; the password is
/// used for one request and never kept.
#[derive(Clone)]
pub struct Cloud {
    app_key: String,
    request_id: String,
    user: Option<String>,
    token: Option<String>,
    expires_at: u64,
    transport: Arc<dyn Transport>,
}

impl std::fmt::Debug for Cloud {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cloud")
            .field("user", &self.user)
            .field("signed_in", &self.is_signed_in())
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

impl Cloud {
    /// A client that is not signed in. `app_key` is the application key the account
    /// service expects ([`super::read_app_key`] reads it from the configuration folder).
    pub fn new(app_key: &str) -> Cloud {
        Cloud::with_transport(app_key, Arc::new(Https::default()))
    }

    /// The same with another [`Transport`] (tests).
    pub fn with_transport(app_key: &str, transport: Arc<dyn Transport>) -> Cloud {
        Cloud {
            app_key: app_key.trim().to_string(),
            request_id: uuid4_hex(),
            user: None,
            token: None,
            expires_at: 0,
            transport,
        }
    }

    async fn request(&self, host: &str, method: &str, path: &str, body: Option<&J>, bearer: Option<&str>) -> CloudResult<Value> {
        // Header order as http.client sends it for the Python client's header dict.
        let mut req = Request::new(method, host, path)
            .header("Accept", "application/json")
            .header("X-Request-ID", self.request_id.clone());
        if let Some(b) = bearer {
            req = req.header("Authorization", format!("Bearer {b}"));
        }
        if let Some(b) = body {
            req = req.header("Content-Type", "application/json; charset=utf-8");
            req.body = Some(b.dumps().into_bytes());
        }
        let reply = self.transport.send(host, req).await?;
        if reply.status != 200 {
            return Err(CloudError::Http {
                what: format!("{method} {}", last_segment(path)),
                status: reply.status,
            });
        }
        Ok(reply.json()?)
    }

    /// Sign in. The password goes into this one request and is not kept. Returns how many
    /// seconds the account token is valid (a day).
    pub async fn login(&mut self, user: &str, password: &str) -> CloudResult<u64> {
        let body = J::O(vec![(
            "userInfo",
            J::O(vec![
                ("userName", J::s(user)),
                ("password", J::s(password)),
                ("applicationKey", J::s(self.app_key.clone())),
            ]),
        )]);
        let r = self
            .request(API_HOST, "POST", "/authentication/v2/rest/user", Some(&body), None)
            .await
            .map_err(|e| match e {
                // Wrong name or password: say that, not a status code.
                CloudError::Http { status: 400 | 401 | 403, .. } => CloudError::SignInRefused,
                other => other,
            })?;
        let token = r
            .get("token")
            .and_then(Value::as_str)
            .ok_or_else(|| CloudError::BadReply("the sign-in reply has no token".to_string()))?;
        let valid = r.get("validSeconds").and_then(Value::as_u64).unwrap_or(0);
        self.user = Some(user.to_string());
        self.token = Some(token.to_string());
        self.expires_at = now_secs() + valid;
        Ok(valid)
    }

    /// Continue with a token from the [token store](super::TokenStore). Fails when it has
    /// run out: the user signs in again.
    pub fn restore(&mut self, stored: &StoredAccount) -> CloudResult<()> {
        if stored.expires_at <= now_secs() {
            return Err(CloudError::NotSignedIn);
        }
        self.user = Some(stored.user.clone());
        self.token = Some(stored.token.clone());
        self.expires_at = stored.expires_at;
        Ok(())
    }

    /// What to put in the token store after a sign-in: the account name, the token and
    /// when it runs out. Never the password.
    pub fn to_stored(&self, display_name: Option<&str>) -> Option<StoredAccount> {
        Some(StoredAccount {
            user: self.user.clone()?,
            token: self.token.clone()?,
            expires_at: self.expires_at,
            name: display_name.map(str::to_string),
        })
    }

    /// Forget the token (sign out). Nothing is sent.
    pub fn logout(&mut self) {
        self.user = None;
        self.token = None;
        self.expires_at = 0;
    }

    /// True while a token is held and has not run out.
    pub fn is_signed_in(&self) -> bool {
        self.token.is_some() && self.expires_at > now_secs()
    }

    /// The signed-in account name.
    pub fn user(&self) -> Option<&str> {
        self.user.as_deref()
    }

    /// When the account token runs out (seconds since 1970).
    pub fn expires_at(&self) -> u64 {
        self.expires_at
    }

    fn bearer(&self) -> CloudResult<&str> {
        if !self.is_signed_in() {
            return Err(CloudError::NotSignedIn);
        }
        Ok(self.token.as_deref().unwrap_or(""))
    }

    /// The signed-in account, as the service describes it (`accounts/current`). The reply
    /// is returned as it came: its fields are not documented in the project's notes.
    pub async fn account(&self) -> CloudResult<Value> {
        let t = self.bearer()?;
        self.request(API_HOST, "GET", "/account/v2/rest/accounts/current", None, Some(t))
            .await
    }

    /// The customers of the signed-in dealer account (`account/v2/rest/customers`, seen on the
    /// wire from Composer). The reply is returned as it came: its fields are not documented.
    pub async fn customers(&self) -> CloudResult<Value> {
        let t = self.bearer()?;
        self.request(API_HOST, "GET", "/account/v2/rest/customers", None, Some(t))
            .await
    }

    /// Ask for a per-controller token. `common_name` is the controller's id (its
    /// certificate common name); `services` is normally [`super::SERVICES`].
    /// Call [`Authorization::check_remote`] on the result before an invite.
    pub async fn authorize(&self, common_name: &str, services: &str) -> CloudResult<Authorization> {
        let t = self.bearer()?;
        let body = J::O(vec![(
            "serviceInfo",
            J::O(vec![("commonName", J::s(common_name)), ("services", J::s(services))]),
        )]);
        let r = self
            .request(API_HOST, "POST", "/authentication/v2/rest/authorization", Some(&body), Some(t))
            .await?;
        let permissions = r
            .get("permissions")
            .and_then(|p| p.get("item"))
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .map(|p| Permission {
                        permission: p.get("permission").and_then(Value::as_str).unwrap_or("").to_string(),
                        granted: p.get("granted").and_then(Value::as_bool).unwrap_or(false),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Authorization {
            permissions,
            token: r
                .get("token")
                .and_then(Value::as_str)
                .ok_or_else(|| CloudError::BadReply("the authorisation reply has no token".to_string()))?
                .to_string(),
            valid_seconds: r.get("validSeconds").and_then(Value::as_u64).unwrap_or(0),
        })
    }

    /// Ask the relay to invite the controller to a control channel. `jwt` is
    /// [`Authorization::token`]. A 403 means remote access is off for the system.
    pub async fn invite(&self, common_name: &str, jwt: &str) -> CloudResult<InviteAnswer> {
        let user = self.user.as_deref().ok_or(CloudError::NotSignedIn)?;
        check_common_name(common_name)?;
        let body = invite_body(common_name, user);
        let path = format!("/connection-manager/http-proxy/v1/rest/controllers/{common_name}/invite");
        let r = self
            .request(REMOTE_HOST, "POST", &path, Some(&body), Some(jwt))
            .await
            .map_err(|e| match e {
                CloudError::Http { status: 403, .. } => CloudError::RemoteAccessOff,
                other => other,
            })?;
        let a = r
            .get("inviteAnswer")
            .ok_or_else(|| CloudError::BadReply("the invite reply has no answer".to_string()))?;
        let port = match a.get("port") {
            Some(Value::Number(n)) => n.as_u64(),
            Some(Value::String(s)) => s.trim().parse().ok(),
            _ => None,
        }
        .and_then(|p| u16::try_from(p).ok())
        .ok_or_else(|| CloudError::BadReply("the invite reply has no port".to_string()))?;
        let link_key = a.get("linkKey").and_then(Value::as_str).unwrap_or("").to_string();
        super::relay::key_bytes(&link_key)?;
        Ok(InviteAnswer {
            host: a
                .get("host")
                .and_then(Value::as_str)
                .ok_or_else(|| CloudError::BadReply("the invite reply has no host".to_string()))?
                .to_string(),
            port,
            link_key,
        })
    }
}

/// A controller id goes into a URL path: letters, digits, `_`, `-` and `.` only.
pub fn check_common_name(common_name: &str) -> CloudResult<()> {
    if common_name.is_empty()
        || !common_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(CloudError::Core(Error::Invalid(
            "that does not look like a controller id".to_string(),
        )));
    }
    Ok(())
}

/// The invite request body, field for field as the Python client sends it.
pub fn invite_body(common_name: &str, user: &str) -> J {
    J::O(vec![(
        "InviteRequest",
        J::O(vec![
            ("deviceUUID", J::s(DEVICE)),
            ("contentType", J::s("XML")),
            ("displayName", J::s("RAS_Application_display_name")),
            ("from", J::s(user)),
            ("remoteServiceIP", J::s("0.0.0.0")),
            ("remoteServiceName", J::s("control-channel")),
            ("remoteServicePort", J::s("0")),
            ("sendRecvMode", J::s("sendrecv")),
            ("secure", J::B(true)),
            ("to", J::s(format!("{common_name}@{REALM}"))),
            ("deviceIPAddresses", J::O(vec![("ipAddress", J::A(vec![J::O(vec![("value", J::s("0.0.0.0"))])]))])),
        ]),
    )])
}

/// Strings anywhere in a JSON document that look like a controller id
/// (`<maker>_<model>_<12 hex digits>`, for example `control4_ea1_000FFF000000`), without
/// duplicates, in the order found.
///
/// This is a **pattern match, not a known field**: the reply of the account service that
/// lists an account's systems is not documented in the project's notes yet. Use it to
/// offer candidates; an authorisation for the id is what proves it.
pub fn controller_ids_in(v: &Value) -> Vec<String> {
    fn looks_like(s: &str) -> bool {
        let parts: Vec<&str> = s.split('_').collect();
        parts.len() >= 2
            && s.len() <= 80
            && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            && parts
                .last()
                .is_some_and(|m| m.len() == 12 && m.chars().all(|c| c.is_ascii_hexdigit()))
    }
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) if looks_like(s) && !out.iter().any(|x| x == s) => out.push(s.clone()),
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(m) => m.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(v, &mut out);
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A scripted account service: records every request, answers from a queue.
    #[derive(Default)]
    pub struct Scripted {
        pub seen: Mutex<Vec<(String, Request)>>,
        pub replies: Mutex<Vec<(u16, String)>>,
    }

    impl Scripted {
        pub fn with(replies: &[(u16, &str)]) -> Arc<Scripted> {
            Arc::new(Scripted {
                seen: Mutex::new(Vec::new()),
                replies: Mutex::new(replies.iter().rev().map(|(s, b)| (*s, b.to_string())).collect()),
            })
        }
    }

    impl Transport for Scripted {
        fn send<'a>(&'a self, host: &'a str, request: Request) -> Pin<Box<dyn Future<Output = Result<Reply>> + Send + 'a>> {
            Box::pin(async move {
                self.seen.lock().unwrap().push((host.to_string(), request));
                let (status, body) = self.replies.lock().unwrap().pop().expect("a scripted reply");
                Ok(Reply {
                    status,
                    reason: String::new(),
                    headers: Vec::new(),
                    body: body.into_bytes(),
                })
            })
        }
    }

    const AUTH: &str = r#"{"permissions":{"item":[{"granted":true,"permission":"/remote"},{"granted":true,"permission":"/remote/director"},{"granted":false,"permission":"/remote/sysman"}]},"token":"JWT.JWT.JWT","validSeconds":600}"#;

    #[tokio::test]
    async fn the_chain_sends_what_the_python_client_sends() {
        let t = Scripted::with(&[
            (200, r#"{"realm":"r","secret":"s","token":"ACCOUNT-TOKEN","validSeconds":86400}"#),
            (200, r#"{"name":"Example Account"}"#),
            (200, AUTH),
            (200, r#"{"inviteAnswer":{"host":"192.0.2.44","linkKey":"00112233445566778899aabbccddeeff00112233","port":8443}}"#),
        ]);
        let mut c = Cloud::with_transport(" APPKEY\n", t.clone());
        assert!(!c.is_signed_in());
        assert!(matches!(c.account().await, Err(CloudError::NotSignedIn)));
        assert_eq!(c.login("dealer@example.invalid", "p\"w é").await.unwrap(), 86400);
        assert!(c.is_signed_in());
        assert_eq!(c.account().await.unwrap()["name"], "Example Account");
        let a = c.authorize("control4_ea1_000FFF000000", crate::cloud::SERVICES).await.unwrap();
        a.check_remote().unwrap();
        let inv = c.invite("control4_ea1_000FFF000000", &a.token).await.unwrap();
        assert_eq!((inv.host.as_str(), inv.port), ("192.0.2.44", 8443));

        let seen = t.seen.lock().unwrap();
        let rid = c.request_id.clone();
        assert_eq!(rid.len(), 32);
        // 1. sign-in
        let (host, r) = &seen[0];
        assert_eq!((host.as_str(), r.method.as_str(), r.path.as_str()), ("apis.control4.com", "POST", "/authentication/v2/rest/user"));
        assert_eq!(
            String::from_utf8(r.body.clone().unwrap()).unwrap(),
            r#"{"userInfo": {"userName": "dealer@example.invalid", "password": "p\"w \u00e9", "applicationKey": "APPKEY"}}"#
        );
        assert_eq!(
            r.headers,
            vec![
                ("Accept".to_string(), "application/json".to_string()),
                ("X-Request-ID".to_string(), rid.clone()),
                ("Content-Type".to_string(), "application/json; charset=utf-8".to_string()),
            ]
        );
        // 2. account read: bearer = account token, no body
        let (_, r) = &seen[1];
        assert_eq!((r.method.as_str(), r.path.as_str(), r.body.is_none()), ("GET", "/account/v2/rest/accounts/current", true));
        assert_eq!(r.headers[2], ("Authorization".to_string(), "Bearer ACCOUNT-TOKEN".to_string()));
        // 3. authorisation
        let (host, r) = &seen[2];
        assert_eq!((host.as_str(), r.path.as_str()), ("apis.control4.com", "/authentication/v2/rest/authorization"));
        assert_eq!(
            String::from_utf8(r.body.clone().unwrap()).unwrap(),
            r#"{"serviceInfo": {"commonName": "control4_ea1_000FFF000000", "services": "director,sysman"}}"#
        );
        // 4. invite: other host, bearer = the per-controller token
        let (host, r) = &seen[3];
        assert_eq!(host, "remote.control4.com");
        assert_eq!(r.path, "/connection-manager/http-proxy/v1/rest/controllers/control4_ea1_000FFF000000/invite");
        assert_eq!(r.headers[2], ("Authorization".to_string(), "Bearer JWT.JWT.JWT".to_string()));
        assert_eq!(
            String::from_utf8(r.body.clone().unwrap()).unwrap(),
            concat!(
                r#"{"InviteRequest": {"deviceUUID": "RAS_Application_UUID", "contentType": "XML", "#,
                r#""displayName": "RAS_Application_display_name", "from": "dealer@example.invalid", "#,
                r#""remoteServiceIP": "0.0.0.0", "remoteServiceName": "control-channel", "remoteServicePort": "0", "#,
                r#""sendRecvMode": "sendrecv", "secure": true, "to": "control4_ea1_000FFF000000@remote.control4.com:5080", "#,
                r#""deviceIPAddresses": {"ipAddress": [{"value": "0.0.0.0"}]}}}"#
            )
        );
    }

    #[tokio::test]
    async fn refusals_are_said_in_plain_words() {
        let t = Scripted::with(&[(401, "{}")]);
        let mut c = Cloud::with_transport("K", t);
        assert!(matches!(c.login("a", "b").await, Err(CloudError::SignInRefused)));
        assert!(!c.is_signed_in());

        let off = r#"{"permissions":{"item":[{"granted":false,"permission":"/remote"},{"granted":false,"permission":"/remote/director"}]},"token":"J","validSeconds":1}"#;
        let t = Scripted::with(&[(200, r#"{"token":"T","validSeconds":60}"#), (200, off), (403, "{}"), (500, "{}")]);
        let mut c = Cloud::with_transport("K", t);
        c.login("a", "b").await.unwrap();
        let a = c.authorize("x_y_000FFF000000", "director,sysman").await.unwrap();
        assert!(matches!(a.check_remote(), Err(CloudError::RemoteAccessOff)));
        assert!(matches!(c.invite("x_y_000FFF000000", "J").await, Err(CloudError::RemoteAccessOff)));
        match c.account().await {
            Err(CloudError::Http { what, status }) => assert_eq!((what.as_str(), status), ("GET current", 500)),
            other => panic!("{other:?}"),
        }
        assert!(c.invite("../etc", "J").await.is_err(), "a controller id never carries a path");
    }

    #[test]
    fn tokens_never_show_in_debug_output() {
        let a = Authorization {
            permissions: vec![],
            token: "SECRET-JWT".into(),
            valid_seconds: 1,
        };
        assert!(!format!("{a:?}").contains("SECRET-JWT"));
        let i = InviteAnswer {
            host: "h".into(),
            port: 1,
            link_key: "00112233445566778899aabbccddeeff00112233".into(),
        };
        assert!(!format!("{i:?}").contains("0011223344"));
        let mut c = Cloud::with_transport("APPKEY-SECRET", Scripted::with(&[]));
        c.token = Some("ACCOUNT-SECRET".into());
        let d = format!("{c:?}");
        assert!(!d.contains("ACCOUNT-SECRET") && !d.contains("APPKEY-SECRET"));
    }

    #[test]
    fn ids_and_uuids() {
        let h = uuid4_hex();
        assert!(h.len() == 32 && h.chars().all(|c| c.is_ascii_hexdigit()) && &h[12..13] == "4");
        let u = uuid4();
        assert_eq!(u.len(), 36);
        assert_ne!(uuid4_hex(), h);
        let v: Value = serde_json::from_str(
            r#"{"a":[{"x":"control4_ea1_000FFF000000"},{"y":"not_an_id"}],"b":"control4_core5_000FFF0000AB","c":"control4_ea1_000FFF000000"}"#,
        )
        .unwrap();
        assert_eq!(controller_ids_in(&v), ["control4_ea1_000FFF000000", "control4_core5_000FFF0000AB"]);
    }
}
