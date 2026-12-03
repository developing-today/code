//! Wire format for the authorizer's login routes (#13710).
//!
//! [`crate::login_authorizer`] is transport-independent: a transport
//! decodes a body into a [`LoginRequest`], dispatches it, and encodes
//! the [`LoginResponse`]. This module is that codec, so every transport
//! (the local `id serve` daemon, a hosted authorizer, a test client)
//! speaks the same bytes.
//!
//! Bodies are one canonical CBOR map ([`CONTENT_TYPE`]), in the same
//! canonical profile and record shapes the binding statements, the
//! challenges and the persisted binding history already use. A client
//! that decodes a challenge therefore re-encodes exactly the bytes the
//! server's signature check covers. Decoders refuse unknown fields,
//! non-canonical encodings and bodies over [`MAX_BODY_BYTES`].
//!
//! | Route | Request fields | Response fields |
//! |-------|----------------|-----------------|
//! | `PUT /login/bindings` | `signed` | `binding` |
//! | `GET /login/bindings` | `account` | `binding` (absent when unbound) |
//! | `POST /login/challenges` | `account`, `purpose` | `challenge` |
//! | `POST /login/challenges/verify` | `response` | `verified` |
//! | `POST /login/opaque/register/start` | `account`, `request` | `response` |
//! | `POST /login/opaque/register/finish` | `account`, `registration`, `wrapped_id_key`, `authority`? | (empty map) |
//! | `POST /login/opaque/login/start` | `account`, `request` | `handle`, `response` |
//! | `POST /login/opaque/login/finish` | `handle`, `finalization` | `session`, `wrapped_id_key` |
//! | `POST /login/oidc/start` | (empty map) | `authorization_url`, `state` |
//! | `POST /login/oidc/finish` | `state`, `code` | `session`, `account` |
//! | `POST /login/session/bindings` | `session`, `signed` | `binding` |
//!
//! `POST /login/bindings` has no wire form, and [`decode_request`]
//! refuses it. Its request carries an
//! [`AuthenticatedAccount`](id_core::login_binding::AuthenticatedAccount),
//! which is evidence the transport's own login flow produced in
//! process; a remote client could only assert one, and an asserted
//! account is not authentication (#5885 invariant 2). Remote clients
//! enrol through a login session at `POST /login/session/bindings`.
//!
//! A `GET` has no body in most HTTP stacks, so a transport serving
//! `GET /login/bindings` takes the request map from somewhere else it
//! chooses (for example a base64url query parameter) and hands the
//! decoded bytes to [`decode_request`]. A dispatch error is the
//! transport's to report; nothing here encodes errors.

use anyhow::{Context as _, Result, bail};
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::login_binding::{
    AuthAccount, Challenge, ChallengePurpose, ChallengeResponse, SignedBinding, StoredBinding,
    VerifiedChallenge,
};
use id_core::opaque_login::ClientUpload;

use crate::login_authorizer::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute};

/// The media type of every login request and response body.
pub const CONTENT_TYPE: &str = "application/cbor";

/// The largest body the codec decodes. Login messages are small: a
/// binding statement, an OPAQUE message or a wrapped ID key.
pub const MAX_BODY_BYTES: usize = 64 * 1024;

/// The largest text field (handles, sessions, `state`, `code`, URLs).
pub const MAX_TEXT_BYTES: usize = 4096;

/// Decodes the body of a request to `route`.
///
/// # Errors
///
/// When the body is too large, not canonical CBOR, not a map of the
/// route's fields, or the route is `POST /login/bindings`, which has no
/// wire form (see the module docs).
pub fn decode_request(route: LoginRoute, body: &[u8]) -> Result<LoginRequest> {
    let value = decode_body(body)?;
    let fields = Fields::new(&value, request_fields(route))?;
    Ok(match route {
        LoginRoute::EnrolBinding => bail!(
            "POST /login/bindings has no wire form; enrol through a login session at \
             POST /login/session/bindings"
        ),
        LoginRoute::UpdateBinding => LoginRequest::Update {
            signed: fields.signed("signed")?,
        },
        LoginRoute::ReadBinding => LoginRequest::Read {
            account: fields.account("account")?,
        },
        LoginRoute::IssueChallenge => LoginRequest::IssueChallenge {
            account: fields.account("account")?,
            purpose: ChallengePurpose::from_wire(fields.get("purpose")?)
                .context("purpose is malformed")?,
        },
        LoginRoute::VerifyChallenge => LoginRequest::VerifyChallenge {
            response: fields.response("response")?,
        },
        LoginRoute::OpaqueRegistrationStart => LoginRequest::OpaqueRegistrationStart {
            account: fields.account("account")?,
            request: fields.bytes("request")?,
        },
        LoginRoute::OpaqueRegistrationFinish => LoginRequest::OpaqueRegistrationFinish {
            account: fields.account("account")?,
            upload: ClientUpload {
                registration: fields.bytes("registration")?,
                wrapped_id_key: fields.bytes("wrapped_id_key")?,
            },
            authority: if fields.has("authority") {
                Some(fields.response("authority")?)
            } else {
                None
            },
        },
        LoginRoute::OpaqueLoginStart => LoginRequest::OpaqueLoginStart {
            account: fields.account("account")?,
            request: fields.bytes("request")?,
        },
        LoginRoute::OpaqueLoginFinish => LoginRequest::OpaqueLoginFinish {
            handle: fields.text("handle")?,
            finalization: fields.bytes("finalization")?,
        },
        LoginRoute::OidcLoginStart => LoginRequest::OidcLoginStart,
        LoginRoute::OidcLoginFinish => LoginRequest::OidcLoginFinish {
            state: fields.text("state")?,
            code: fields.text("code")?,
        },
        LoginRoute::EnrolWithSession => LoginRequest::EnrolWithSession {
            session: fields.text("session")?,
            signed: fields.signed("signed")?,
        },
    })
}

/// Encodes a request for the client side, with the route it goes to.
///
/// # Errors
///
/// For [`LoginRequest::Enrol`], which has no wire form (see the module
/// docs), or if the encoder rejects the value.
pub fn encode_request(request: &LoginRequest) -> Result<(LoginRoute, Vec<u8>)> {
    let entries = match request {
        LoginRequest::Enrol { .. } => bail!(
            "POST /login/bindings has no wire form; enrol through a login session at \
             POST /login/session/bindings"
        ),
        LoginRequest::Update { signed } => vec![("signed", signed.to_wire())],
        LoginRequest::Read { account } => vec![("account", account.to_wire())],
        LoginRequest::IssueChallenge { account, purpose } => vec![
            ("account", account.to_wire()),
            ("purpose", purpose.to_wire()),
        ],
        LoginRequest::VerifyChallenge { response } => vec![("response", response.to_wire())],
        LoginRequest::OpaqueRegistrationStart { account, request }
        | LoginRequest::OpaqueLoginStart { account, request } => vec![
            ("account", account.to_wire()),
            ("request", Value::Bytes(request.clone())),
        ],
        LoginRequest::OpaqueRegistrationFinish {
            account,
            upload,
            authority,
        } => {
            let mut entries = vec![
                ("account", account.to_wire()),
                ("registration", Value::Bytes(upload.registration.clone())),
                (
                    "wrapped_id_key",
                    Value::Bytes(upload.wrapped_id_key.clone()),
                ),
            ];
            if let Some(authority) = authority {
                entries.push(("authority", authority.to_wire()));
            }
            entries
        }
        LoginRequest::OpaqueLoginFinish {
            handle,
            finalization,
        } => vec![
            ("handle", text(handle)),
            ("finalization", Value::Bytes(finalization.clone())),
        ],
        LoginRequest::OidcLoginStart => Vec::new(),
        LoginRequest::OidcLoginFinish { state, code } => {
            vec![("state", text(state)), ("code", text(code))]
        }
        LoginRequest::EnrolWithSession { session, signed } => {
            vec![("session", text(session)), ("signed", signed.to_wire())]
        }
    };
    Ok((LoginAuthorizer::route_of(request), encode_body(entries)?))
}

/// Encodes a response for the transport to send back.
///
/// # Errors
///
/// If the encoder rejects the value.
pub fn encode_response(response: &LoginResponse) -> Result<Vec<u8>> {
    let entries = match response {
        LoginResponse::Binding(binding) | LoginResponse::CurrentBinding(Some(binding)) => {
            vec![("binding", binding.to_wire())]
        }
        LoginResponse::CurrentBinding(None) | LoginResponse::OpaqueRegistered => Vec::new(),
        LoginResponse::Challenge(challenge) => vec![("challenge", challenge.to_wire())],
        LoginResponse::Verified(verified) => vec![("verified", verified.to_wire())],
        LoginResponse::OpaqueRegistrationResponse(bytes) => {
            vec![("response", Value::Bytes(bytes.clone()))]
        }
        LoginResponse::OpaqueLoginStarted { handle, response } => vec![
            ("handle", text(handle)),
            ("response", Value::Bytes(response.clone())),
        ],
        LoginResponse::OpaqueLoggedIn {
            session,
            wrapped_id_key,
        } => vec![
            ("session", text(session)),
            ("wrapped_id_key", Value::Bytes(wrapped_id_key.clone())),
        ],
        LoginResponse::OidcLoginStarted {
            authorization_url,
            state,
        } => vec![
            ("authorization_url", text(authorization_url)),
            ("state", text(state)),
        ],
        LoginResponse::OidcLoggedIn { session, account } => {
            vec![("session", text(session)), ("account", account.to_wire())]
        }
    };
    encode_body(entries)
}

/// Decodes, on the client side, the response to a request sent to
/// `route`.
///
/// # Errors
///
/// When the body is too large, not canonical CBOR, or not a map of the
/// route's response fields.
pub fn decode_response(route: LoginRoute, body: &[u8]) -> Result<LoginResponse> {
    let value = decode_body(body)?;
    let fields = Fields::new(&value, response_fields(route))?;
    Ok(match route {
        LoginRoute::EnrolBinding | LoginRoute::UpdateBinding | LoginRoute::EnrolWithSession => {
            LoginResponse::Binding(fields.binding("binding")?)
        }
        LoginRoute::ReadBinding => LoginResponse::CurrentBinding(if fields.has("binding") {
            Some(fields.binding("binding")?)
        } else {
            None
        }),
        LoginRoute::IssueChallenge => LoginResponse::Challenge(
            Challenge::from_wire(fields.get("challenge")?).context("challenge is malformed")?,
        ),
        LoginRoute::VerifyChallenge => LoginResponse::Verified(
            VerifiedChallenge::from_wire(fields.get("verified")?)
                .context("verified is malformed")?,
        ),
        LoginRoute::OpaqueRegistrationStart => {
            LoginResponse::OpaqueRegistrationResponse(fields.bytes("response")?)
        }
        LoginRoute::OpaqueRegistrationFinish => LoginResponse::OpaqueRegistered,
        LoginRoute::OpaqueLoginStart => LoginResponse::OpaqueLoginStarted {
            handle: fields.text("handle")?,
            response: fields.bytes("response")?,
        },
        LoginRoute::OpaqueLoginFinish => LoginResponse::OpaqueLoggedIn {
            session: fields.text("session")?,
            wrapped_id_key: fields.bytes("wrapped_id_key")?,
        },
        LoginRoute::OidcLoginStart => LoginResponse::OidcLoginStarted {
            authorization_url: fields.text("authorization_url")?,
            state: fields.text("state")?,
        },
        LoginRoute::OidcLoginFinish => LoginResponse::OidcLoggedIn {
            session: fields.text("session")?,
            account: fields.account("account")?,
        },
    })
}

/// Decodes `body` for `route`, dispatches it, and encodes the answer:
/// the whole of a transport's handler apart from its framing and its
/// error reporting.
///
/// # Errors
///
/// As [`decode_request`] and [`LoginAuthorizer::dispatch`].
pub fn serve(
    authorizer: &LoginAuthorizer,
    route: LoginRoute,
    body: &[u8],
    now: u64,
) -> Result<Vec<u8>> {
    let request = decode_request(route, body)?;
    encode_response(&authorizer.dispatch(request, now)?)
}

const fn request_fields(route: LoginRoute) -> &'static [&'static str] {
    match route {
        LoginRoute::EnrolBinding | LoginRoute::OidcLoginStart => &[],
        LoginRoute::UpdateBinding => &["signed"],
        LoginRoute::ReadBinding => &["account"],
        LoginRoute::IssueChallenge => &["account", "purpose"],
        LoginRoute::VerifyChallenge => &["response"],
        LoginRoute::OpaqueRegistrationStart | LoginRoute::OpaqueLoginStart => {
            &["account", "request"]
        }
        LoginRoute::OpaqueRegistrationFinish => {
            &["account", "registration", "wrapped_id_key", "authority"]
        }
        LoginRoute::OpaqueLoginFinish => &["handle", "finalization"],
        LoginRoute::OidcLoginFinish => &["state", "code"],
        LoginRoute::EnrolWithSession => &["session", "signed"],
    }
}

const fn response_fields(route: LoginRoute) -> &'static [&'static str] {
    match route {
        LoginRoute::EnrolBinding
        | LoginRoute::UpdateBinding
        | LoginRoute::ReadBinding
        | LoginRoute::EnrolWithSession => &["binding"],
        LoginRoute::IssueChallenge => &["challenge"],
        LoginRoute::VerifyChallenge => &["verified"],
        LoginRoute::OpaqueRegistrationStart => &["response"],
        LoginRoute::OpaqueRegistrationFinish => &[],
        LoginRoute::OpaqueLoginStart => &["handle", "response"],
        LoginRoute::OpaqueLoginFinish => &["session", "wrapped_id_key"],
        LoginRoute::OidcLoginStart => &["authorization_url", "state"],
        LoginRoute::OidcLoginFinish => &["session", "account"],
    }
}

fn decode_body(body: &[u8]) -> Result<Value> {
    if body.len() > MAX_BODY_BYTES {
        bail!(
            "login body is {} bytes, over the {MAX_BODY_BYTES}-byte limit",
            body.len()
        );
    }
    decode_canonical(body).context("login body is not canonical CBOR")
}

fn encode_body(entries: Vec<(&'static str, Value)>) -> Result<Vec<u8>> {
    let map = Value::Map(entries.into_iter().map(|(k, v)| (text(k), v)).collect());
    let body = encode_canonical(&map).context("encoding a login body")?;
    if body.len() > MAX_BODY_BYTES {
        bail!(
            "login body is {} bytes, over the {MAX_BODY_BYTES}-byte limit",
            body.len()
        );
    }
    Ok(body)
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

/// Strict field access over a decoded body map.
struct Fields<'a> {
    entries: &'a [(Value, Value)],
}

impl<'a> Fields<'a> {
    fn new(value: &'a Value, known: &[&str]) -> Result<Self> {
        let Value::Map(entries) = value else {
            bail!("login body is not a map");
        };
        for (key, _) in entries {
            match key {
                Value::Text(name) if known.contains(&name.as_str()) => {}
                Value::Text(name) => bail!("login body carries an unknown field {name:?}"),
                _ => bail!("login body has a key that is not text"),
            }
        }
        Ok(Self { entries })
    }

    fn has(&self, name: &str) -> bool {
        self.entries
            .iter()
            .any(|(key, _)| matches!(key, Value::Text(k) if k == name))
    }

    fn get(&self, name: &str) -> Result<&'a Value> {
        self.entries
            .iter()
            .find(|(key, _)| matches!(key, Value::Text(k) if k == name))
            .map(|(_, value)| value)
            .with_context(|| format!("login body is missing {name}"))
    }

    fn text(&self, name: &str) -> Result<String> {
        match self.get(name)? {
            Value::Text(value) if value.is_empty() => bail!("{name} is empty"),
            Value::Text(value) if value.len() > MAX_TEXT_BYTES => bail!("{name} is too long"),
            Value::Text(value) => Ok(value.clone()),
            _ => bail!("{name} is not text"),
        }
    }

    fn bytes(&self, name: &str) -> Result<Vec<u8>> {
        match self.get(name)? {
            Value::Bytes(value) => Ok(value.clone()),
            _ => bail!("{name} is not a byte string"),
        }
    }

    fn account(&self, name: &str) -> Result<AuthAccount> {
        AuthAccount::from_wire(self.get(name)?).with_context(|| format!("{name} is malformed"))
    }

    fn signed(&self, name: &str) -> Result<SignedBinding> {
        SignedBinding::from_wire(self.get(name)?).with_context(|| format!("{name} is malformed"))
    }

    fn binding(&self, name: &str) -> Result<StoredBinding> {
        StoredBinding::from_wire(self.get(name)?).with_context(|| format!("{name} is malformed"))
    }

    fn response(&self, name: &str) -> Result<ChallengeResponse> {
        ChallengeResponse::from_wire(self.get(name)?)
            .with_context(|| format!("{name} is malformed"))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::sync::Arc;

    use ed25519_dalek::SigningKey;
    use id_core::canonical_cbor::{Value, encode_canonical};
    use id_core::login_binding::{
        AuthAccount, AuthenticatedAccount, BindingStatement, ChallengePurpose, ChallengeResponse,
        CustodyProfile, SignedBinding,
    };
    use id_core::opaque_login::{
        ClientUpload, OpaqueServer, client_login_start, client_registration_start,
    };
    use redb::Database;
    use tempfile::tempdir;

    use super::{
        MAX_BODY_BYTES, decode_request, decode_response, encode_request, encode_response, serve,
    };
    use crate::login_authorizer::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute};
    use crate::login_binding::LoginBindingStore;
    use crate::opaque_accounts::OpaqueAccountStore;

    const NOW: u64 = 1_767_225_600;

    fn authorizer(directory: &tempfile::TempDir) -> LoginAuthorizer {
        let database = Arc::new(Database::create(directory.path().join("id.redb")).unwrap());
        let store = LoginBindingStore::new(Arc::clone(&database)).unwrap();
        let accounts = OpaqueAccountStore::new(database).unwrap();
        LoginAuthorizer::new(store, "id-login", 300)
            .unwrap()
            .with_opaque(OpaqueServer::generate(), accounts)
    }

    /// One round trip as a remote client sees it: encode, serve the
    /// bytes, decode the answer.
    fn call(
        authorizer: &LoginAuthorizer,
        request: &LoginRequest,
        now: u64,
    ) -> anyhow::Result<LoginResponse> {
        let (route, body) = encode_request(request)?;
        let answer = serve(authorizer, route, &body, now)?;
        decode_response(route, &answer)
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
    fn opaque_login_enrol_and_challenge_over_the_wire() {
        let directory = tempdir().unwrap();
        let authorizer = authorizer(&directory);
        let key = SigningKey::from_bytes(&[9; 32]);
        let account = AuthAccount::opaque("alice").unwrap();
        let password = b"correct horse";

        // Registration.
        let (request, pending) = client_registration_start(password).unwrap();
        let LoginResponse::OpaqueRegistrationResponse(response) = call(
            &authorizer,
            &LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request,
            },
            NOW,
        )
        .unwrap() else {
            panic!("registration start answers with the OPRF response");
        };
        let upload = pending.finish(password, &response, &key).unwrap();
        let registered = call(
            &authorizer,
            &LoginRequest::OpaqueRegistrationFinish {
                account: account.clone(),
                upload,
                authority: None,
            },
            NOW,
        )
        .unwrap();
        assert_eq!(registered, LoginResponse::OpaqueRegistered);

        // Login; the wrapped key opens only client-side.
        let (request, pending) = client_login_start(password).unwrap();
        let LoginResponse::OpaqueLoginStarted { handle, response } = call(
            &authorizer,
            &LoginRequest::OpaqueLoginStart {
                account: account.clone(),
                request,
            },
            NOW,
        )
        .unwrap() else {
            panic!("login start answers with a handle");
        };
        let (finalization, unwrapper) = pending.finish(password, &response).unwrap();
        let LoginResponse::OpaqueLoggedIn {
            session,
            wrapped_id_key,
        } = call(
            &authorizer,
            &LoginRequest::OpaqueLoginFinish {
                handle,
                finalization,
            },
            NOW + 1,
        )
        .unwrap()
        else {
            panic!("login finish answers with a session");
        };
        let recovered = unwrapper.unwrap_id_key(&wrapped_id_key).unwrap();
        assert_eq!(recovered.to_bytes(), key.to_bytes());

        // Unbound before enrolment, bound after.
        let read = LoginRequest::Read {
            account: account.clone(),
        };
        assert_eq!(
            call(&authorizer, &read, NOW + 1).unwrap(),
            LoginResponse::CurrentBinding(None)
        );
        let LoginResponse::Binding(stored) = call(
            &authorizer,
            &LoginRequest::EnrolWithSession {
                session,
                signed: first(&account, &recovered),
            },
            NOW + 2,
        )
        .unwrap() else {
            panic!("session enrolment answers with the binding");
        };
        assert_eq!(
            call(&authorizer, &read, NOW + 2).unwrap(),
            LoginResponse::CurrentBinding(Some(stored))
        );

        // A challenge decoded by the client is signed over the bytes
        // the server checks.
        let LoginResponse::Challenge(challenge) = call(
            &authorizer,
            &LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::DeviceEnrolment {
                    device_key: SigningKey::from_bytes(&[3; 32]).verifying_key().to_bytes(),
                    scope: vec!["world-a:read".to_owned()],
                },
            },
            NOW + 3,
        )
        .unwrap() else {
            panic!("issue answers with a challenge");
        };
        let response = challenge.sign(&recovered).unwrap();
        let LoginResponse::Verified(verified) = call(
            &authorizer,
            &LoginRequest::VerifyChallenge { response },
            NOW + 4,
        )
        .unwrap() else {
            panic!("verify answers with the verified challenge");
        };
        assert_eq!(verified.challenge, challenge);
        assert_eq!(verified.signer, key.verifying_key().to_bytes());

        // Single-use: the same response fails a second time.
        assert!(
            call(
                &authorizer,
                &LoginRequest::VerifyChallenge { response },
                NOW + 4
            )
            .is_err()
        );
    }

    #[test]
    fn a_client_asserted_session_has_no_wire_form() {
        let account = AuthAccount::opaque("mallory").unwrap();
        let key = SigningKey::from_bytes(&[5; 32]);
        let enrol = LoginRequest::Enrol {
            session: AuthenticatedAccount::from_verified_login(account.clone()),
            signed: first(&account, &key),
        };
        assert!(encode_request(&enrol).is_err());

        // Hand-built: the fields of a session enrolment sent to the
        // in-process route are refused too.
        let body = encode_canonical(&Value::Map(vec![
            (Value::Text("session".to_owned()), account.to_wire()),
            (
                Value::Text("signed".to_owned()),
                first(&account, &key).to_wire(),
            ),
        ]))
        .unwrap();
        assert!(decode_request(LoginRoute::EnrolBinding, &body).is_err());
        let empty = encode_canonical(&Value::Map(Vec::new())).unwrap();
        assert!(decode_request(LoginRoute::EnrolBinding, &empty).is_err());
    }

    #[test]
    fn every_request_and_response_round_trips() {
        let account = AuthAccount::oidc("https://accounts.google.com", "42").unwrap();
        let key = SigningKey::from_bytes(&[7; 32]);
        let response = ChallengeResponse {
            nonce: [1; 32],
            signature: [2; 64],
        };
        let requests = [
            LoginRequest::Update {
                signed: first(&account, &key),
            },
            LoginRequest::Read {
                account: account.clone(),
            },
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::PasswordReplacement,
            },
            LoginRequest::VerifyChallenge { response },
            LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request: vec![1, 2, 3],
            },
            LoginRequest::OpaqueRegistrationFinish {
                account: account.clone(),
                upload: ClientUpload {
                    registration: vec![4],
                    wrapped_id_key: vec![5, 6],
                },
                authority: Some(response),
            },
            LoginRequest::OpaqueRegistrationFinish {
                account: account.clone(),
                upload: ClientUpload {
                    registration: vec![4],
                    wrapped_id_key: vec![5, 6],
                },
                authority: None,
            },
            LoginRequest::OpaqueLoginStart {
                account: account.clone(),
                request: vec![7],
            },
            LoginRequest::OpaqueLoginFinish {
                handle: "h".to_owned(),
                finalization: vec![8],
            },
            LoginRequest::OidcLoginStart,
            LoginRequest::OidcLoginFinish {
                state: "s".to_owned(),
                code: "c".to_owned(),
            },
            LoginRequest::EnrolWithSession {
                session: "t".to_owned(),
                signed: first(&account, &key),
            },
        ];
        for request in requests {
            let (route, body) = encode_request(&request).unwrap();
            let decoded = decode_request(route, &body).unwrap();
            // LoginRequest has no PartialEq; its encoding is canonical,
            // so equal bytes are equal requests.
            assert_eq!(encode_request(&decoded).unwrap(), (route, body));
        }

        let responses = [
            (LoginRoute::ReadBinding, LoginResponse::CurrentBinding(None)),
            (
                LoginRoute::OpaqueRegistrationStart,
                LoginResponse::OpaqueRegistrationResponse(vec![1]),
            ),
            (
                LoginRoute::OpaqueRegistrationFinish,
                LoginResponse::OpaqueRegistered,
            ),
            (
                LoginRoute::OpaqueLoginStart,
                LoginResponse::OpaqueLoginStarted {
                    handle: "h".to_owned(),
                    response: vec![2],
                },
            ),
            (
                LoginRoute::OpaqueLoginFinish,
                LoginResponse::OpaqueLoggedIn {
                    session: "s".to_owned(),
                    wrapped_id_key: vec![3],
                },
            ),
            (
                LoginRoute::OidcLoginStart,
                LoginResponse::OidcLoginStarted {
                    authorization_url: "https://accounts.google.com/o/oauth2/v2/auth?x=1"
                        .to_owned(),
                    state: "st".to_owned(),
                },
            ),
            (
                LoginRoute::OidcLoginFinish,
                LoginResponse::OidcLoggedIn {
                    session: "s".to_owned(),
                    account: account.clone(),
                },
            ),
        ];
        for (route, response) in responses {
            let body = encode_response(&response).unwrap();
            assert_eq!(decode_response(route, &body).unwrap(), response);
        }
    }

    #[test]
    fn malformed_bodies_are_refused() {
        let account = AuthAccount::opaque("alice").unwrap();
        let (route, body) = encode_request(&LoginRequest::Read {
            account: account.clone(),
        })
        .unwrap();
        assert!(decode_request(route, &body).is_ok());

        // Trailing bytes, a non-map body and an over-size body.
        let mut trailing = body.clone();
        trailing.push(0);
        assert!(decode_request(route, &trailing).is_err());
        let array = encode_canonical(&Value::Array(Vec::new())).unwrap();
        assert!(decode_request(route, &array).is_err());
        let huge = vec![0u8; MAX_BODY_BYTES + 1];
        assert!(decode_request(route, &huge).is_err());

        // A field the route does not take, and a missing one.
        let extra = encode_canonical(&Value::Map(vec![
            (Value::Text("account".to_owned()), account.to_wire()),
            (Value::Text("zzz".to_owned()), Value::Null),
        ]))
        .unwrap();
        assert!(decode_request(route, &extra).is_err());
        let missing = encode_canonical(&Value::Map(Vec::new())).unwrap();
        assert!(decode_request(route, &missing).is_err());

        // Empty and wrongly typed text fields.
        let empty_state = encode_canonical(&Value::Map(vec![
            (Value::Text("state".to_owned()), Value::Text(String::new())),
            (Value::Text("code".to_owned()), Value::Text("c".to_owned())),
        ]))
        .unwrap();
        assert!(decode_request(LoginRoute::OidcLoginFinish, &empty_state).is_err());
        let bytes_code = encode_canonical(&Value::Map(vec![
            (Value::Text("state".to_owned()), Value::Text("s".to_owned())),
            (Value::Text("code".to_owned()), Value::Bytes(vec![1])),
        ]))
        .unwrap();
        assert!(decode_request(LoginRoute::OidcLoginFinish, &bytes_code).is_err());
    }
}
