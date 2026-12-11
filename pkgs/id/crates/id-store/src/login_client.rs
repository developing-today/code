//! The client side of the login wire over HTTP (#13710).
//!
//! [`LoginHttpClient`] sends a [`LoginRequest`] to an authorizer that
//! mounts the login routes (for example `id_web::login_router`) and
//! decodes the [`LoginResponse`]. The bytes are the canonical CBOR of
//! [`crate::login_wire`], so a client and a server built from this
//! crate agree on every record, and a challenge the client signs is
//! the exact challenge the server checks.
//!
//! The base URL must be `https` (plain `http` only on a loopback host,
//! for tests and a local daemon). No request follows a redirect, every
//! answer is read under [`MAX_BODY_BYTES`], and a success must carry
//! the CBOR media type. `GET /login/bindings` carries its request map
//! as the body, as the mounted router reads it.
//!
//! A refused login (`403`) carries no detail: the server keeps the
//! reason to itself so a failed login does not say which part failed.
//! A malformed request (`400`) carries the server's short reason.

use std::fmt;
use std::io::Read as _;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use reqwest::header::{ACCEPT, CONTENT_TYPE as CONTENT_TYPE_HEADER};

use crate::login_authorizer::{LoginRequest, LoginResponse};
use crate::login_wire::{CONTENT_TYPE, MAX_BODY_BYTES, decode_response, encode_request};
use crate::oidc_relying_party::secure_url;

/// Connect timeout for every login request.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Whole-request timeout for every login request. OPAQUE and the OIDC
/// code exchange both run on the server inside one request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The most of a `400` reason kept in an error.
const MAX_REASON_BYTES: usize = 256;

/// A client for one authorizer's login routes.
pub struct LoginHttpClient {
    client: reqwest::blocking::Client,
    base: String,
}

impl fmt::Debug for LoginHttpClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginHttpClient")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl LoginHttpClient {
    /// A client for the authorizer at `base_url` (the origin, or a
    /// prefix the routes are mounted under).
    ///
    /// # Errors
    ///
    /// A base URL that is not `https` (or `http` on a loopback host),
    /// or one with a query or fragment, or an HTTP client that cannot
    /// be built.
    pub fn new(base_url: &str) -> Result<Self> {
        if !secure_url(base_url) {
            bail!("login server URL must be https (or http on a loopback host)");
        }
        if base_url.contains(['?', '#']) {
            bail!("login server URL must not carry a query or fragment");
        }
        let client = reqwest::blocking::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|err| transport(&err))?;
        Ok(Self {
            client,
            base: base_url.trim_end_matches('/').to_owned(),
        })
    }

    /// The base URL every route is joined to.
    pub fn base_url(&self) -> &str {
        &self.base
    }

    /// Send `request` to its route and decode the answer.
    ///
    /// # Errors
    ///
    /// A request with no wire form (`POST /login/bindings`), a failed
    /// or redirected request, a non-success answer, an answer that is
    /// not CBOR or is over [`MAX_BODY_BYTES`], or a body that does not
    /// decode as the route's response.
    pub fn call(&self, request: &LoginRequest) -> Result<LoginResponse> {
        let (route, body) = encode_request(request)?;
        let method = reqwest::Method::from_bytes(route.method().as_bytes())
            .map_err(|_err| anyhow!("login route has no HTTP method"))?;
        let response = self
            .client
            .request(method, format!("{}{}", self.base, route.path()))
            .header(CONTENT_TYPE_HEADER, CONTENT_TYPE)
            .header(ACCEPT, CONTENT_TYPE)
            .body(body)
            .send()
            .map_err(|err| transport(&err))?;
        let status = response.status();
        if !status.is_success() {
            let code = status.as_u16();
            return Err(match code {
                400 => anyhow!(
                    "login server rejected the request: {}",
                    reason(response).unwrap_or_else(|| "no reason given".to_owned())
                ),
                403 => anyhow!("login refused"),
                413 => anyhow!("login request is too large for the server"),
                415 => anyhow!("login server does not accept CBOR at this route"),
                _ => anyhow!("login server answered {code}"),
            });
        }
        let is_cbor = response
            .headers()
            .get(CONTENT_TYPE_HEADER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .is_some_and(|media| media.trim().eq_ignore_ascii_case(CONTENT_TYPE));
        if !is_cbor {
            bail!("login server answered without the CBOR media type");
        }
        decode_response(route, &read_capped(response, MAX_BODY_BYTES)?)
    }
}

fn read_capped(response: reqwest::blocking::Response, cap: usize) -> Result<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|declared| declared > cap as u64)
    {
        bail!("login server response is too large");
    }
    let mut bytes = Vec::new();
    response
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| anyhow!("login server response read failed: {err}"))?;
    if bytes.len() > cap {
        bail!("login server response is too large");
    }
    Ok(bytes)
}

/// The server's short `400` reason, printable characters only.
fn reason(response: reqwest::blocking::Response) -> Option<String> {
    let mut bytes = Vec::new();
    response
        .take(MAX_REASON_BYTES as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    let text: String = String::from_utf8_lossy(&bytes)
        .chars()
        .filter(|ch| !ch.is_control())
        .collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn transport(err: &reqwest::Error) -> anyhow::Error {
    // Keep the message to the failure kind; reqwest errors can carry
    // the full URL.
    let kind = if err.is_timeout() {
        "timed out"
    } else if err.is_connect() {
        "connection failed"
    } else if err.is_redirect() {
        "redirect refused"
    } else {
        "request failed"
    };
    anyhow!("login server {kind}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    use ed25519_dalek::SigningKey;
    use id_core::login_binding::{
        AuthAccount, AuthenticatedAccount, BindingStatement, ChallengePurpose, CustodyProfile,
        SignedBinding,
    };
    use id_core::opaque_login::{OpaqueServer, client_login_start, client_registration_start};
    use redb::Database;
    use tempfile::tempdir;

    use super::*;
    use crate::login_authorizer::{LoginAuthorizer, LoginRoute};
    use crate::login_binding::LoginBindingStore;
    use crate::login_wire::serve;
    use crate::opaque_accounts::OpaqueAccountStore;

    const NOW: u64 = 1_767_225_600;

    /// Every mounted route, for the stub's method/path lookup.
    const ROUTES: [LoginRoute; 11] = [
        LoginRoute::UpdateBinding,
        LoginRoute::ReadBinding,
        LoginRoute::IssueChallenge,
        LoginRoute::VerifyChallenge,
        LoginRoute::OpaqueRegistrationStart,
        LoginRoute::OpaqueRegistrationFinish,
        LoginRoute::OpaqueLoginStart,
        LoginRoute::OpaqueLoginFinish,
        LoginRoute::OidcLoginStart,
        LoginRoute::OidcLoginFinish,
        LoginRoute::EnrolWithSession,
    ];

    /// One answer from the stub: status, content type, body.
    type Answer = (u16, &'static str, Vec<u8>);

    /// The request lines a stub has seen.
    type Seen = Arc<Mutex<Vec<String>>>;

    /// A loopback HTTP server: one request per connection, answered by
    /// `answer(method, path, body)`. Returns the base URL and the
    /// recorded request lines.
    fn stub(answer: impl Fn(&str, &str, &[u8]) -> Answer + Send + 'static) -> (String, Seen) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let thread_seen = Arc::clone(&seen);
        std::thread::spawn(move || {
            let serve_one = |stream: std::net::TcpStream| -> std::io::Result<()> {
                let mut writer = stream.try_clone()?;
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                reader.read_line(&mut line)?;
                let mut length = 0usize;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header)?;
                    let header = header.trim_end().to_owned();
                    if header.is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                std::io::Read::read_exact(&mut reader, &mut body)?;
                let mut parts = line.split(' ');
                let method = parts.next().unwrap_or_default().to_owned();
                let path = parts.next().unwrap_or_default().to_owned();
                thread_seen.lock().unwrap().push(format!("{method} {path}"));
                let (status, media, text) = answer(&method, &path, &body);
                let mut reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: {media}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    text.len()
                )
                .into_bytes();
                reply.extend_from_slice(&text);
                writer.write_all(&reply)
            };
            for stream in listener.incoming().flatten() {
                let _ = serve_one(stream);
            }
        });
        (base, seen)
    }

    /// A stub that serves `authorizer` the way the mounted router does,
    /// at the time in `now` (shared so a test can move it).
    fn server(authorizer: LoginAuthorizer, now: Arc<Mutex<u64>>) -> (String, Seen) {
        stub(move |method, path, body| {
            let Some(route) = ROUTES
                .into_iter()
                .find(|route| route.method() == method && route.path() == path)
            else {
                return (404, "text/plain", Vec::new());
            };
            let at = *now.lock().unwrap();
            match serve(&authorizer, route, body, at) {
                Ok(answer) => (200, CONTENT_TYPE, answer),
                Err(_) => (403, "text/plain", b"login refused".to_vec()),
            }
        })
    }

    fn authorizer(directory: &tempfile::TempDir) -> LoginAuthorizer {
        let database = Arc::new(Database::create(directory.path().join("id.redb")).unwrap());
        let store = LoginBindingStore::new(Arc::clone(&database)).unwrap();
        let accounts = OpaqueAccountStore::new(database).unwrap();
        LoginAuthorizer::new(store, "id-login", 300)
            .unwrap()
            .with_opaque(OpaqueServer::generate(), accounts)
    }

    fn first(account: &AuthAccount, key: &SigningKey) -> SignedBinding {
        let statement = BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [4; 32],
            generation: 1,
            prev: None,
        };
        SignedBinding::enrol(statement, key).unwrap()
    }

    #[test]
    fn opaque_login_enrol_and_challenge_over_http() {
        let directory = tempdir().unwrap();
        let now = Arc::new(Mutex::new(NOW));
        let (base, seen) = server(authorizer(&directory), Arc::clone(&now));
        let client = LoginHttpClient::new(&format!("{base}/")).unwrap();
        assert_eq!(client.base_url(), base);
        let key = SigningKey::from_bytes(&[9; 32]);
        let account = AuthAccount::opaque("alice").unwrap();
        let password = b"correct horse";

        let (request, pending) = client_registration_start(password).unwrap();
        let LoginResponse::OpaqueRegistrationResponse(response) = client
            .call(&LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request,
            })
            .unwrap()
        else {
            panic!("registration start answers with the OPRF response");
        };
        let upload = pending.finish(password, &response, &key).unwrap();
        assert_eq!(
            client
                .call(&LoginRequest::OpaqueRegistrationFinish {
                    account: account.clone(),
                    upload,
                    authority: None,
                })
                .unwrap(),
            LoginResponse::OpaqueRegistered
        );

        let (request, pending) = client_login_start(password).unwrap();
        let LoginResponse::OpaqueLoginStarted { handle, response } = client
            .call(&LoginRequest::OpaqueLoginStart {
                account: account.clone(),
                request,
            })
            .unwrap()
        else {
            panic!("login start answers with a handle");
        };
        let (finalization, unwrapper) = pending.finish(password, &response).unwrap();
        let LoginResponse::OpaqueLoggedIn {
            session,
            wrapped_id_key,
        } = client
            .call(&LoginRequest::OpaqueLoginFinish {
                handle,
                finalization,
            })
            .unwrap()
        else {
            panic!("login finish answers with a session");
        };
        let recovered = unwrapper.unwrap_id_key(&wrapped_id_key).unwrap();
        assert_eq!(recovered.to_bytes(), key.to_bytes());

        let read = LoginRequest::Read {
            account: account.clone(),
        };
        assert_eq!(
            client.call(&read).unwrap(),
            LoginResponse::CurrentBinding(None)
        );
        let LoginResponse::Binding(stored) = client
            .call(&LoginRequest::EnrolWithSession {
                session,
                signed: first(&account, &recovered),
            })
            .unwrap()
        else {
            panic!("session enrolment answers with the binding");
        };
        assert_eq!(
            client.call(&read).unwrap(),
            LoginResponse::CurrentBinding(Some(stored))
        );

        *now.lock().unwrap() = NOW + 1;
        let LoginResponse::Challenge(challenge) = client
            .call(&LoginRequest::IssueChallenge {
                account,
                purpose: ChallengePurpose::LoginAcceptance,
            })
            .unwrap()
        else {
            panic!("issue answers with a challenge");
        };
        let response = challenge.sign(&recovered).unwrap();
        let LoginResponse::Verified(verified) = client
            .call(&LoginRequest::VerifyChallenge { response })
            .unwrap()
        else {
            panic!("verify answers with the verified challenge");
        };
        assert_eq!(verified.challenge, challenge);

        // Single-use: a replay is refused, with no detail.
        let replay = client
            .call(&LoginRequest::VerifyChallenge { response })
            .unwrap_err();
        assert_eq!(replay.to_string(), "login refused");

        let seen = seen.lock().unwrap();
        assert!(seen.contains(&"GET /login/bindings".to_owned()));
        assert!(seen.contains(&"POST /login/session/bindings".to_owned()));
        assert!(seen.contains(&"POST /login/challenges/verify".to_owned()));
    }

    #[test]
    fn a_client_asserted_session_is_never_sent() {
        let (base, seen) = stub(|_, _, _| (200, CONTENT_TYPE, Vec::new()));
        let client = LoginHttpClient::new(&base).unwrap();
        let account = AuthAccount::opaque("alice").unwrap();
        let key = SigningKey::from_bytes(&[9; 32]);
        let enrol = LoginRequest::Enrol {
            session: AuthenticatedAccount::from_verified_login(account.clone()),
            signed: first(&account, &key),
        };
        assert!(client.call(&enrol).is_err());
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn insecure_bases_and_bad_answers_are_refused() {
        assert!(LoginHttpClient::new("http://example.com").is_err());
        assert!(LoginHttpClient::new("ftp://localhost").is_err());
        assert!(LoginHttpClient::new("https://example.com/?x=1").is_err());
        assert!(LoginHttpClient::new("https://example.com/login-api").is_ok());

        let read = LoginRequest::Read {
            account: AuthAccount::opaque("alice").unwrap(),
        };
        let error = |answer: Answer| {
            let (base, _) = stub(move |_, _, _| answer.clone());
            LoginHttpClient::new(&base)
                .unwrap()
                .call(&read)
                .unwrap_err()
                .to_string()
        };
        assert_eq!(
            error((400, "text/plain", b"unknown field\x07 `x`".to_vec())),
            "login server rejected the request: unknown field `x`"
        );
        assert_eq!(
            error((403, "text/plain", b"detail".to_vec())),
            "login refused"
        );
        assert_eq!(
            error((413, "text/plain", Vec::new())),
            "login request is too large for the server"
        );
        assert_eq!(
            error((415, "text/plain", Vec::new())),
            "login server does not accept CBOR at this route"
        );
        assert_eq!(
            error((302, "text/plain", Vec::new())),
            "login server answered 302"
        );
        assert_eq!(
            error((200, "application/json", b"{}".to_vec())),
            "login server answered without the CBOR media type"
        );
        assert_eq!(
            error((200, CONTENT_TYPE, vec![0; MAX_BODY_BYTES + 1])),
            "login server response is too large"
        );
        // A truncated CBOR map is not the route's response.
        let truncated = error((200, "application/cbor; charset=binary", vec![0xa1]));
        assert!(!truncated.contains("media type"));
    }
}
