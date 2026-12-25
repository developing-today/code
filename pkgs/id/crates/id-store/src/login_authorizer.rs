//! Authorizer routes for the keyless-custody login (#13710).
//!
//! Slices 1–3 landed the login core in `id-core` (binding statements,
//! the registry's authorization rules, OIDC/OPAQUE flows, ID-key
//! challenges) and slice 4 persisted the registry in
//! [`crate::login_binding::LoginBindingStore`]. What was missing — the
//! remainder named when that work was released — is the authorizer
//! surface itself: the routes a transport serves and a client calls.
//!
//! This module is that surface, transport-independent so the local
//! `id serve` daemon and a hosted authorizer mount exactly the same
//! handlers:
//!
//! | Method | Path                     | Route              |
//! |--------|--------------------------|--------------------|
//! | POST   | `/login/bindings`        | enrol a binding    |
//! | PUT    | `/login/bindings`        | update a binding   |
//! | GET    | `/login/bindings`        | read a binding     |
//! | POST   | `/login/challenges`      | issue a challenge  |
//! | POST   | `/login/challenges/verify` | verify a response |
//! | POST   | `/login/opaque/register/start`  | OPAQUE registration, step 2 |
//! | POST   | `/login/opaque/register/finish` | OPAQUE registration, step 4 |
//! | POST   | `/login/opaque/login/start`     | OPAQUE login, step 2 |
//! | POST   | `/login/opaque/login/finish`    | OPAQUE login, step 4 |
//! | POST   | `/login/oidc/start`             | OIDC login, authorization URL |
//! | POST   | `/login/oidc/finish`            | OIDC login, code exchange |
//! | POST   | `/login/session/bindings`       | enrol from a login session |
//!
//! A transport decodes its wire format into a [`LoginRequest`], calls
//! [`LoginAuthorizer::dispatch`], and encodes the [`LoginResponse`].
//! [`crate::login_wire`] is that wire format (canonical CBOR), so
//! every transport and client speaks the same bytes.
//! Authentication stays where the core puts it: an enrolment request
//! carries the [`AuthenticatedAccount`] the caller's login flow (OIDC
//! ID Token validation or the OPAQUE exchange) produced — evidence of
//! authentication only, which can start an enrolment for an unbound
//! account and nothing else (#5885 invariant 2). Binding changes and
//! challenge verification are authorised by the client-held ID key
//! alone, exactly as `id-core` specifies.
//!
//! Challenges are single-use and short-lived, so the issuer's
//! outstanding set lives in this process's memory (behind a mutex);
//! bindings are durable in the store and every route re-reads the
//! persisted registry, so an enrolment served by one route call is
//! visible to the next.
//!
//! ## OPAQUE password login
//!
//! An authorizer built [`LoginAuthorizer::with_opaque`] also serves the
//! OPAQUE flow itself, so a transport never has to trust a
//! client-asserted [`AuthenticatedAccount`]:
//!
//! * Registration stores the
//!   [`OpaqueAccountRecord`](id_core::opaque_login::OpaqueAccountRecord) (password file and
//!   wrapped ID key ciphertext) in [`OpaqueAccountStore`]. The first
//!   registration of an account needs nothing more. Replacing an
//!   existing record (a password change), or registering an account
//!   that is already bound, needs a verified
//!   [`ChallengePurpose::PasswordReplacement`] challenge signed by the
//!   bound ID key, so knowing the account name never lets anyone swap
//!   the password file or the wrapped key. Replacement never touches
//!   the binding.
//! * Login start answers with the OPAQUE credential response and a
//!   single-use handle; an unknown account gets OPAQUE's decoy, so the
//!   answer does not reveal whether the account exists.
//! * Login finish checks the finalization server-side and returns a
//!   single-use session token plus the account's wrapped ID key, which
//!   only the client's password-derived key opens.
//! * `POST /login/session/bindings` enrols a first binding from that
//!   session. The session is consumed by the attempt, success or not.
//!
//! Pending logins and sessions live in memory with the challenge
//! lifetime and a size cap, like the issuer's outstanding challenges.
//!
//! ## OIDC login
//!
//! An authorizer built [`LoginAuthorizer::with_oidc`] serves the
//! authorization-code flow with PKCE as a relying party (see
//! [`crate::oidc_relying_party`]). Start answers with the URL to send
//! the user agent to and the `state` the provider will echo; the PKCE
//! verifier and nonce stay on the server under that `state`. Finish
//! takes the `state` and `code`, exchanges the code through the
//! deployment's [`OidcProvider`], validates the ID Token, and answers
//! with the same kind of single-use session the OPAQUE login issues,
//! plus the account pointer the client needs for its binding
//! statement. A login session from either flow enrols a first binding
//! at `POST /login/session/bindings` and does nothing else; a bound
//! account's session is refused there, so an OIDC login can never
//! replace the bound key (#5885 invariants 2 and 5).

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::{Result, bail};
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingRegistry, Challenge, ChallengeIssuer,
    ChallengePurpose, ChallengeResponse, NoRecoveryThreshold, RecoveryThreshold, SignedBinding,
    StoredBinding, VerifiedChallenge,
};
use id_core::oidc_login::random_token;
use id_core::opaque_login::{ClientUpload, OpaqueServer, PendingServerLogin};

use crate::login_binding::LoginBindingStore;
use crate::oidc_relying_party::{OidcConfig, OidcProvider, OidcRelyingParty, PendingOidc};
use crate::opaque_accounts::OpaqueAccountStore;

/// The most OPAQUE logins that may be between start and finish at once.
pub const MAX_PENDING_LOGINS: usize = 1024;

/// The most unused login sessions held at once.
pub const MAX_LOGIN_SESSIONS: usize = 1024;

/// The most OIDC logins that may be between start and finish at once.
pub const MAX_PENDING_OIDC_LOGINS: usize = 1024;

/// The route a [`LoginRequest`] is dispatched to. The method/path
/// pairs are the contract a transport mounts; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginRoute {
    /// `POST /login/bindings`
    EnrolBinding,
    /// `PUT /login/bindings`
    UpdateBinding,
    /// `GET /login/bindings`
    ReadBinding,
    /// `POST /login/challenges`
    IssueChallenge,
    /// `POST /login/challenges/verify`
    VerifyChallenge,
    /// `POST /login/opaque/register/start`
    OpaqueRegistrationStart,
    /// `POST /login/opaque/register/finish`
    OpaqueRegistrationFinish,
    /// `POST /login/opaque/login/start`
    OpaqueLoginStart,
    /// `POST /login/opaque/login/finish`
    OpaqueLoginFinish,
    /// `POST /login/oidc/start`
    OidcLoginStart,
    /// `POST /login/oidc/finish`
    OidcLoginFinish,
    /// `POST /login/session/bindings`
    EnrolWithSession,
}

impl LoginRoute {
    /// The HTTP method a transport mounts this route under.
    pub const fn method(&self) -> &'static str {
        match self {
            Self::EnrolBinding
            | Self::IssueChallenge
            | Self::VerifyChallenge
            | Self::OpaqueRegistrationStart
            | Self::OpaqueRegistrationFinish
            | Self::OpaqueLoginStart
            | Self::OpaqueLoginFinish
            | Self::OidcLoginStart
            | Self::OidcLoginFinish
            | Self::EnrolWithSession => "POST",
            Self::UpdateBinding => "PUT",
            Self::ReadBinding => "GET",
        }
    }

    /// The HTTP path a transport mounts this route under.
    pub const fn path(&self) -> &'static str {
        match self {
            Self::EnrolBinding | Self::UpdateBinding | Self::ReadBinding => "/login/bindings",
            Self::IssueChallenge => "/login/challenges",
            Self::VerifyChallenge => "/login/challenges/verify",
            Self::OpaqueRegistrationStart => "/login/opaque/register/start",
            Self::OpaqueRegistrationFinish => "/login/opaque/register/finish",
            Self::OpaqueLoginStart => "/login/opaque/login/start",
            Self::OpaqueLoginFinish => "/login/opaque/login/finish",
            Self::OidcLoginStart => "/login/oidc/start",
            Self::OidcLoginFinish => "/login/oidc/finish",
            Self::EnrolWithSession => "/login/session/bindings",
        }
    }
}

/// One authorizer request, decoded from the transport's wire format.
#[derive(Debug, Clone)]
pub enum LoginRequest {
    /// Enrol the first binding for an authenticated account. The
    /// session is the login flow's output; it is not key authority.
    Enrol {
        /// The account whose login flow succeeded.
        session: AuthenticatedAccount,
        /// The binding signed by the client-held ID key.
        signed: SignedBinding,
    },
    /// Replace a binding, authorised by the current key or the
    /// recovery threshold inside the signed statement.
    Update {
        /// The replacement binding, with its authority.
        signed: SignedBinding,
    },
    /// Read the current binding for an account, if any.
    Read {
        /// The account to read the binding of.
        account: AuthAccount,
    },
    /// Issue a fresh ID-key challenge for a bound account.
    IssueChallenge {
        /// The bound account the challenge is for.
        account: AuthAccount,
        /// What the signature will authorise.
        purpose: ChallengePurpose,
    },
    /// Verify a challenge response against the bound key. The
    /// challenge is consumed by the attempt, success or failure.
    VerifyChallenge {
        /// The client's answer to an issued challenge.
        response: ChallengeResponse,
    },
    /// OPAQUE registration step 2: evaluate the client's blinded
    /// registration request.
    OpaqueRegistrationStart {
        /// The OPAQUE account being registered.
        account: AuthAccount,
        /// The serialized `RegistrationRequest`.
        request: Vec<u8>,
    },
    /// OPAQUE registration step 4: store the client's upload.
    OpaqueRegistrationFinish {
        /// The OPAQUE account being registered.
        account: AuthAccount,
        /// The registration upload and wrapped ID key.
        upload: ClientUpload,
        /// A [`ChallengePurpose::PasswordReplacement`] response signed
        /// by the bound ID key. Required when the account already has
        /// a record or a binding; ignored otherwise.
        authority: Option<ChallengeResponse>,
    },
    /// OPAQUE login step 2: answer the client's credential request.
    OpaqueLoginStart {
        /// The OPAQUE account logging in.
        account: AuthAccount,
        /// The serialized `CredentialRequest`.
        request: Vec<u8>,
    },
    /// OPAQUE login step 4: check the client's finalization.
    OpaqueLoginFinish {
        /// The handle [`LoginResponse::OpaqueLoginStarted`] returned.
        handle: String,
        /// The serialized `CredentialFinalization`.
        finalization: Vec<u8>,
    },
    /// Start an OIDC login: a fresh authorization request.
    OidcLoginStart,
    /// Finish an OIDC login with what the provider redirected back.
    /// The `state` is consumed by the attempt, success or failure.
    OidcLoginFinish {
        /// The `state` [`LoginResponse::OidcLoginStarted`] returned.
        state: String,
        /// The authorization code from the redirect.
        code: String,
    },
    /// Enrol the first binding for the account a login session
    /// authenticated. The session is consumed by the attempt.
    EnrolWithSession {
        /// The token [`LoginResponse::OpaqueLoggedIn`] or
        /// [`LoginResponse::OidcLoggedIn`] returned.
        session: String,
        /// The binding signed by the client-held ID key.
        signed: SignedBinding,
    },
}

/// The response to a dispatched [`LoginRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoginResponse {
    /// A binding was enrolled or updated; the stored record.
    Binding(StoredBinding),
    /// The current binding for the account, if one exists.
    CurrentBinding(Option<StoredBinding>),
    /// A freshly issued challenge for the client to sign.
    Challenge(Challenge),
    /// A challenge response verified against the bound key.
    Verified(VerifiedChallenge),
    /// The serialized OPAQUE `RegistrationResponse`.
    OpaqueRegistrationResponse(Vec<u8>),
    /// The OPAQUE record was stored.
    OpaqueRegistered,
    /// The OPAQUE credential response and the handle to finish with.
    OpaqueLoginStarted {
        /// Single-use handle for [`LoginRequest::OpaqueLoginFinish`].
        handle: String,
        /// The serialized `CredentialResponse`.
        response: Vec<u8>,
    },
    /// The login succeeded.
    OpaqueLoggedIn {
        /// Single-use session for [`LoginRequest::EnrolWithSession`].
        session: String,
        /// The account's ID key ciphertext, opened client-side.
        wrapped_id_key: Vec<u8>,
    },
    /// Where to send the user agent to log in with the provider.
    OidcLoginStarted {
        /// The provider's authorization URL, with PKCE challenge,
        /// `state` and `nonce`.
        authorization_url: String,
        /// The `state` the provider echoes on its redirect.
        state: String,
    },
    /// The OIDC login succeeded.
    OidcLoggedIn {
        /// Single-use session for [`LoginRequest::EnrolWithSession`].
        session: String,
        /// The `(iss, sub)` account pointer the login authenticated,
        /// which the client's binding statement names.
        account: AuthAccount,
    },
}

struct PendingLogin {
    login: PendingServerLogin,
    expires_at: u64,
}

struct LoginSession {
    account: AuthenticatedAccount,
    expires_at: u64,
}

/// The server-held OPAQUE state behind the OPAQUE routes.
struct OpaqueLogin {
    server: OpaqueServer,
    accounts: OpaqueAccountStore,
    registration: Mutex<()>,
    pending: Mutex<HashMap<String, PendingLogin>>,
}

/// The relying party behind the OIDC routes and its started logins.
struct OidcLogin {
    party: OidcRelyingParty,
    pending: Mutex<HashMap<String, PendingOidc>>,
}

/// The authorizer: the login-binding store plus the challenge issuer
/// for one audience, behind the route dispatch above.
pub struct LoginAuthorizer {
    store: LoginBindingStore,
    issuer: Mutex<ChallengeIssuer>,
    recovery: Box<dyn RecoveryThreshold + Send + Sync>,
    ttl_secs: u64,
    sessions: Mutex<HashMap<String, LoginSession>>,
    opaque: Option<OpaqueLogin>,
    oidc: Option<OidcLogin>,
}

impl std::fmt::Debug for LoginAuthorizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginAuthorizer")
            .field("ttl_secs", &self.ttl_secs)
            .field("opaque", &self.opaque.is_some())
            .field("oidc", &self.oidc.is_some())
            .finish_non_exhaustive()
    }
}

impl LoginAuthorizer {
    /// An authorizer over `store` issuing challenges for `audience`
    /// that live `ttl_secs`, with no recovery threshold configured
    /// (every recovery proof is rejected, per
    /// [`NoRecoveryThreshold`]).
    ///
    /// # Errors
    ///
    /// [`id_core::login_binding::BindingError`] for a bad audience or
    /// a zero challenge lifetime.
    pub fn new(store: LoginBindingStore, audience: &str, ttl_secs: u64) -> Result<Self> {
        Self::with_recovery(store, audience, ttl_secs, Box::new(NoRecoveryThreshold))
    }

    /// An authorizer with an explicit #5888 recovery-threshold
    /// verifier for binding updates.
    ///
    /// # Errors
    ///
    /// As [`LoginAuthorizer::new`].
    pub fn with_recovery(
        store: LoginBindingStore,
        audience: &str,
        ttl_secs: u64,
        recovery: Box<dyn RecoveryThreshold + Send + Sync>,
    ) -> Result<Self> {
        Ok(Self {
            store,
            issuer: Mutex::new(ChallengeIssuer::new(audience, ttl_secs)?),
            recovery,
            ttl_secs,
            sessions: Mutex::new(HashMap::new()),
            opaque: None,
            oidc: None,
        })
    }

    /// Serve the OPAQUE registration and login routes with `server`'s
    /// long-term secrets over `accounts`. Pending logins and sessions
    /// live as long as a challenge does.
    #[must_use]
    pub fn with_opaque(mut self, server: OpaqueServer, accounts: OpaqueAccountStore) -> Self {
        self.opaque = Some(OpaqueLogin {
            server,
            accounts,
            registration: Mutex::new(()),
            pending: Mutex::new(HashMap::new()),
        });
        self
    }

    /// Serve the OIDC login routes as the relying party `config`
    /// describes, with `provider` for the network legs. A started
    /// login lives as long as a challenge does.
    ///
    /// # Errors
    ///
    /// An unusable configuration (see [`OidcConfig::validate`]).
    pub fn with_oidc(
        mut self,
        config: OidcConfig,
        provider: Box<dyn OidcProvider>,
    ) -> Result<Self> {
        self.oidc = Some(OidcLogin {
            party: OidcRelyingParty::new(config, provider)?,
            pending: Mutex::new(HashMap::new()),
        });
        Ok(self)
    }

    /// Serve one route at time `now` (unix seconds; only the
    /// challenge routes use it).
    ///
    /// # Errors
    ///
    /// The store's persistence errors, and the
    /// [`id_core::login_binding::BindingError`] the core's
    /// authorization rules reject the request with (already bound,
    /// not bound, bad signature, expired or unknown challenge, …).
    pub fn dispatch(&self, request: LoginRequest, now: u64) -> Result<LoginResponse> {
        match request {
            LoginRequest::Enrol { session, signed } => {
                let stored = self.store.enrol(&session, signed, self.recovery.as_ref())?;
                Ok(LoginResponse::Binding(stored))
            }
            LoginRequest::Update { signed } => {
                let stored = self.store.update(signed, self.recovery.as_ref())?;
                Ok(LoginResponse::Binding(stored))
            }
            LoginRequest::Read { account } => {
                let binding = self.store.binding(&account, self.recovery.as_ref())?;
                Ok(LoginResponse::CurrentBinding(binding))
            }
            LoginRequest::IssueChallenge { account, purpose } => {
                let registry = self.registry_snapshot()?;
                let mut issuer = self.issuer.lock().map_err(poisoned)?;
                let challenge = issuer.issue(&registry, &account, purpose, now)?;
                Ok(LoginResponse::Challenge(challenge))
            }
            LoginRequest::VerifyChallenge { response } => {
                let registry = self.registry_snapshot()?;
                let mut issuer = self.issuer.lock().map_err(poisoned)?;
                let verified = issuer.verify(&registry, &response, now)?;
                Ok(LoginResponse::Verified(verified))
            }
            LoginRequest::OpaqueRegistrationStart { account, request } => {
                let opaque = self.opaque()?;
                let response = opaque.server.registration_response(&account, &request)?;
                Ok(LoginResponse::OpaqueRegistrationResponse(response))
            }
            LoginRequest::OpaqueRegistrationFinish {
                account,
                upload,
                authority,
            } => {
                self.finish_registration(&account, &upload, authority, now)?;
                Ok(LoginResponse::OpaqueRegistered)
            }
            LoginRequest::OpaqueLoginStart { account, request } => {
                let opaque = self.opaque()?;
                let record = opaque.accounts.record(&account)?;
                let (response, login) =
                    opaque
                        .server
                        .login_response(&account, record.as_ref(), &request)?;
                let handle = random_token();
                let mut pending = opaque.pending.lock().map_err(poisoned)?;
                admit(&mut pending, now, MAX_PENDING_LOGINS, |entry| {
                    entry.expires_at
                })?;
                pending.insert(
                    handle.clone(),
                    PendingLogin {
                        login,
                        expires_at: now.saturating_add(self.ttl_secs),
                    },
                );
                drop(pending);
                Ok(LoginResponse::OpaqueLoginStarted { handle, response })
            }
            LoginRequest::OpaqueLoginFinish {
                handle,
                finalization,
            } => self.finish_login(&handle, &finalization, now),
            LoginRequest::OidcLoginStart => {
                let oidc = self.oidc()?;
                let (authorization_url, state, started) =
                    oidc.party.start(now.saturating_add(self.ttl_secs));
                let mut pending = oidc.pending.lock().map_err(poisoned)?;
                admit(&mut pending, now, MAX_PENDING_OIDC_LOGINS, |entry| {
                    entry.expires_at
                })?;
                pending.insert(state.clone(), started);
                drop(pending);
                Ok(LoginResponse::OidcLoginStarted {
                    authorization_url,
                    state,
                })
            }
            LoginRequest::OidcLoginFinish { state, code } => {
                let oidc = self.oidc()?;
                let entry = oidc.pending.lock().map_err(poisoned)?.remove(&state);
                let Some(started) = entry.filter(|entry| now < entry.expires_at) else {
                    bail!("unknown or expired OIDC login state");
                };
                let authenticated = oidc.party.finish(&started, &code, now)?;
                let account = authenticated.account().clone();
                let session = self.open_session(authenticated, now)?;
                Ok(LoginResponse::OidcLoggedIn { session, account })
            }
            LoginRequest::EnrolWithSession { session, signed } => {
                let entry = self.sessions.lock().map_err(poisoned)?.remove(&session);
                let Some(entry) = entry.filter(|entry| now < entry.expires_at) else {
                    bail!("unknown or expired login session");
                };
                let stored = self
                    .store
                    .enrol(&entry.account, signed, self.recovery.as_ref())?;
                Ok(LoginResponse::Binding(stored))
            }
        }
    }

    /// The route a request belongs to, for transport logging/routing.
    pub const fn route_of(request: &LoginRequest) -> LoginRoute {
        match request {
            LoginRequest::Enrol { .. } => LoginRoute::EnrolBinding,
            LoginRequest::Update { .. } => LoginRoute::UpdateBinding,
            LoginRequest::Read { .. } => LoginRoute::ReadBinding,
            LoginRequest::IssueChallenge { .. } => LoginRoute::IssueChallenge,
            LoginRequest::VerifyChallenge { .. } => LoginRoute::VerifyChallenge,
            LoginRequest::OpaqueRegistrationStart { .. } => LoginRoute::OpaqueRegistrationStart,
            LoginRequest::OpaqueRegistrationFinish { .. } => LoginRoute::OpaqueRegistrationFinish,
            LoginRequest::OpaqueLoginStart { .. } => LoginRoute::OpaqueLoginStart,
            LoginRequest::OpaqueLoginFinish { .. } => LoginRoute::OpaqueLoginFinish,
            LoginRequest::OidcLoginStart => LoginRoute::OidcLoginStart,
            LoginRequest::OidcLoginFinish { .. } => LoginRoute::OidcLoginFinish,
            LoginRequest::EnrolWithSession { .. } => LoginRoute::EnrolWithSession,
        }
    }

    fn registry_snapshot(&self) -> Result<BindingRegistry> {
        self.store.registry_snapshot(self.recovery.as_ref())
    }

    fn opaque(&self) -> Result<&OpaqueLogin> {
        match &self.opaque {
            Some(opaque) => Ok(opaque),
            None => bail!("OPAQUE login is not configured on this authorizer"),
        }
    }

    fn oidc(&self) -> Result<&OidcLogin> {
        match &self.oidc {
            Some(oidc) => Ok(oidc),
            None => bail!("OIDC login is not configured on this authorizer"),
        }
    }

    /// Hold a single-use session for an authenticated account.
    fn open_session(&self, account: AuthenticatedAccount, now: u64) -> Result<String> {
        let session = random_token();
        let mut sessions = self.sessions.lock().map_err(poisoned)?;
        admit(&mut sessions, now, MAX_LOGIN_SESSIONS, |entry| {
            entry.expires_at
        })?;
        sessions.insert(
            session.clone(),
            LoginSession {
                account,
                expires_at: now.saturating_add(self.ttl_secs),
            },
        );
        drop(sessions);
        Ok(session)
    }

    /// Store a registration upload. A first registration of an unbound
    /// account is open; anything that would replace an existing record
    /// or attach a password to a bound account needs a
    /// `PasswordReplacement` challenge signed by the bound key.
    fn finish_registration(
        &self,
        account: &AuthAccount,
        upload: &ClientUpload,
        authority: Option<ChallengeResponse>,
        now: u64,
    ) -> Result<()> {
        let opaque = self.opaque()?;
        let registering = opaque.registration.lock().map_err(poisoned)?;
        let existing = opaque.accounts.record(account)?;
        let bound = self
            .store
            .binding(account, self.recovery.as_ref())?
            .is_some();
        if existing.is_some() || bound {
            let Some(response) = authority else {
                bail!(
                    "this account is already registered; replacing its password needs a \
                     password-replacement challenge signed by the bound ID key"
                );
            };
            let registry = self.registry_snapshot()?;
            let verified = self
                .issuer
                .lock()
                .map_err(poisoned)?
                .verify(&registry, &response, now)?;
            if verified.challenge.account != *account {
                bail!("the password-replacement challenge is for another account");
            }
            if verified.challenge.purpose != ChallengePurpose::PasswordReplacement {
                bail!("the challenge does not authorise a password replacement");
            }
        }
        let record = opaque.server.finish_registration(upload)?;
        let stored = opaque.accounts.put(account, &record);
        drop(registering);
        stored
    }

    fn finish_login(&self, handle: &str, finalization: &[u8], now: u64) -> Result<LoginResponse> {
        let opaque = self.opaque()?;
        let entry = opaque.pending.lock().map_err(poisoned)?.remove(handle);
        let Some(entry) = entry.filter(|entry| now < entry.expires_at) else {
            bail!("unknown or expired login handle");
        };
        let authenticated = entry.login.finish(finalization)?;
        let Some(record) = opaque.accounts.record(authenticated.account())? else {
            bail!("password login failed");
        };
        let session = self.open_session(authenticated, now)?;
        Ok(LoginResponse::OpaqueLoggedIn {
            session,
            wrapped_id_key: record.wrapped_id_key,
        })
    }
}

/// Drop expired entries, then refuse a new one if the map is full.
fn admit<T>(
    entries: &mut HashMap<String, T>,
    now: u64,
    cap: usize,
    expires_at: impl Fn(&T) -> u64,
) -> Result<()> {
    entries.retain(|_, entry| now < expires_at(entry));
    if entries.len() >= cap {
        bail!("too many logins in progress; try again shortly");
    }
    Ok(())
}

fn poisoned<T>(_: std::sync::PoisonError<T>) -> anyhow::Error {
    anyhow::anyhow!("login challenge issuer lock poisoned")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::sync::Arc;

    use ed25519_dalek::SigningKey;
    use id_core::login_binding::{
        AuthAccount, AuthenticatedAccount, BindingError, BindingStatement, ChallengePurpose,
        ChallengeResponse, CustodyProfile, SignedBinding,
    };
    use id_core::opaque_login::{OpaqueServer, client_login_start, client_registration_start};
    use redb::Database;
    use tempfile::tempdir;

    use super::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute};
    use crate::login_binding::LoginBindingStore;
    use crate::opaque_accounts::OpaqueAccountStore;

    const NOW: u64 = 1_767_225_600;

    fn statement(account: &AuthAccount, key: &SigningKey, generation: u64) -> BindingStatement {
        BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [4; 32],
            generation,
            prev: None,
        }
    }

    fn authorizer(directory: &tempfile::TempDir) -> (LoginAuthorizer, std::path::PathBuf) {
        let path = directory.path().join("id.redb");
        let database = Arc::new(Database::create(&path).expect("create store"));
        let store = LoginBindingStore::new(database).expect("binding store");
        let authorizer = LoginAuthorizer::new(store, "id-login", 300).expect("authorizer");
        (authorizer, path)
    }

    fn enrol(
        authorizer: &LoginAuthorizer,
        account: &AuthAccount,
        key: &SigningKey,
    ) -> LoginResponse {
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(statement(account, key, 1), key).expect("sign enrolment");
        authorizer
            .dispatch(LoginRequest::Enrol { session, signed }, NOW)
            .expect("enrol route")
    }

    #[test]
    fn routes_carry_the_transport_contract() {
        assert_eq!(LoginRoute::EnrolBinding.method(), "POST");
        assert_eq!(LoginRoute::EnrolBinding.path(), "/login/bindings");
        assert_eq!(LoginRoute::UpdateBinding.method(), "PUT");
        assert_eq!(LoginRoute::ReadBinding.method(), "GET");
        assert_eq!(LoginRoute::IssueChallenge.path(), "/login/challenges");
        assert_eq!(
            LoginRoute::VerifyChallenge.path(),
            "/login/challenges/verify"
        );
        assert_eq!(LoginRoute::OpaqueLoginStart.method(), "POST");
        assert_eq!(
            LoginRoute::OpaqueRegistrationFinish.path(),
            "/login/opaque/register/finish"
        );
        assert_eq!(
            LoginRoute::EnrolWithSession.path(),
            "/login/session/bindings"
        );
        assert_eq!(LoginRoute::OidcLoginStart.method(), "POST");
        assert_eq!(LoginRoute::OidcLoginStart.path(), "/login/oidc/start");
        assert_eq!(LoginRoute::OidcLoginFinish.path(), "/login/oidc/finish");
    }

    #[test]
    fn enrol_read_challenge_verify_round_trip() -> anyhow::Result<()> {
        let directory = tempdir()?;
        let (authorizer, _) = authorizer(&directory);
        let key = SigningKey::from_bytes(&[9; 32]);
        let account = AuthAccount::opaque("alice")?;

        // Unbound: reading is empty and a challenge cannot be issued —
        // there is no key to sign one (#5885 invariant 2).
        let read = authorizer.dispatch(
            LoginRequest::Read {
                account: account.clone(),
            },
            NOW,
        )?;
        assert_eq!(read, LoginResponse::CurrentBinding(None));
        let refused = authorizer.dispatch(
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::LoginAcceptance,
            },
            NOW,
        );
        assert!(matches!(
            refused.unwrap_err().downcast_ref::<BindingError>(),
            Some(BindingError::NotBound)
        ));

        // Enrol through the route, then read the stored binding back.
        let LoginResponse::Binding(stored) = enrol(&authorizer, &account, &key) else {
            panic!("enrol route must answer with the stored binding");
        };
        assert_eq!(
            stored.statement.id_public_key,
            key.verifying_key().to_bytes()
        );
        let read = authorizer.dispatch(
            LoginRequest::Read {
                account: account.clone(),
            },
            NOW,
        )?;
        assert_eq!(read, LoginResponse::CurrentBinding(Some(stored)));

        // A second enrolment over the same login is refused: auth
        // success alone never replaces a binding.
        let again = {
            let session = AuthenticatedAccount::from_verified_login(account.clone());
            let other = SigningKey::from_bytes(&[3; 32]);
            let signed = SignedBinding::enrol(statement(&account, &other, 1), &other)?;
            authorizer.dispatch(LoginRequest::Enrol { session, signed }, NOW)
        };
        assert!(matches!(
            again.unwrap_err().downcast_ref::<BindingError>(),
            Some(BindingError::AlreadyBound)
        ));

        // Issue → sign → verify, naming the device-enrolment scope.
        let LoginResponse::Challenge(challenge) = authorizer.dispatch(
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::DeviceEnrolment {
                    device_key: SigningKey::from_bytes(&[5; 32]).verifying_key().to_bytes(),
                    scope: vec!["world:alpha:read".to_owned()],
                },
            },
            NOW,
        )?
        else {
            panic!("issue route must answer with a challenge");
        };
        let response = challenge.sign(&key)?;
        let LoginResponse::Verified(verified) =
            authorizer.dispatch(LoginRequest::VerifyChallenge { response }, NOW + 1)?
        else {
            panic!("verify route must answer with the verified challenge");
        };
        assert_eq!(verified.signer, key.verifying_key().to_bytes());
        assert_eq!(verified.challenge.account, account);

        // Single-use: the same response a second time is unknown.
        let replay = authorizer.dispatch(LoginRequest::VerifyChallenge { response }, NOW + 2);
        assert!(matches!(
            replay.unwrap_err().downcast_ref::<BindingError>(),
            Some(BindingError::UnknownChallenge)
        ));
        Ok(())
    }

    #[test]
    fn wrong_key_signature_is_rejected_and_consumes_the_challenge() -> anyhow::Result<()> {
        let directory = tempdir()?;
        let (authorizer, _) = authorizer(&directory);
        let key = SigningKey::from_bytes(&[9; 32]);
        let account = AuthAccount::oidc("https://accounts.example", "subject-1")?;
        enrol(&authorizer, &account, &key);

        let LoginResponse::Challenge(challenge) = authorizer.dispatch(
            LoginRequest::IssueChallenge {
                account,
                purpose: ChallengePurpose::LoginAcceptance,
            },
            NOW,
        )?
        else {
            panic!("issue route must answer with a challenge");
        };
        let stranger = SigningKey::from_bytes(&[7; 32]);
        let forged = challenge.sign(&stranger)?;
        let refused =
            authorizer.dispatch(LoginRequest::VerifyChallenge { response: forged }, NOW + 1);
        assert!(matches!(
            refused.unwrap_err().downcast_ref::<BindingError>(),
            Some(BindingError::BadSignature { .. })
        ));
        // The failed attempt consumed the challenge: even the right
        // key cannot answer it now.
        let response = challenge.sign(&key)?;
        let replay = authorizer.dispatch(LoginRequest::VerifyChallenge { response }, NOW + 2);
        assert!(matches!(
            replay.unwrap_err().downcast_ref::<BindingError>(),
            Some(BindingError::UnknownChallenge)
        ));
        Ok(())
    }

    #[test]
    fn update_rotates_the_bound_key_and_bindings_survive_reopen() -> anyhow::Result<()> {
        let directory = tempdir()?;
        let (authorizer, path) = authorizer(&directory);
        let old_key = SigningKey::from_bytes(&[9; 32]);
        let new_key = SigningKey::from_bytes(&[11; 32]);
        let account = AuthAccount::opaque("alice")?;
        let LoginResponse::Binding(first) = enrol(&authorizer, &account, &old_key) else {
            panic!("enrol route must answer with the stored binding");
        };

        // Rotate under the current key's authority, through the route.
        let mut next = statement(&account, &new_key, 2);
        next.prev = Some(first.statement_hash);
        let signed = SignedBinding::update(next, &new_key, &old_key)?;
        let LoginResponse::Binding(rotated) =
            authorizer.dispatch(LoginRequest::Update { signed }, NOW)?
        else {
            panic!("update route must answer with the stored binding");
        };
        assert_eq!(
            rotated.statement.id_public_key,
            new_key.verifying_key().to_bytes()
        );
        drop(authorizer);

        // A fresh authorizer over the reopened store sees the rotated
        // binding, and challenges verify against the new key only.
        let database = Arc::new(Database::open(&path)?);
        let store = LoginBindingStore::new(database)?;
        let reopened = LoginAuthorizer::new(store, "id-login", 300)?;
        let read = reopened.dispatch(
            LoginRequest::Read {
                account: account.clone(),
            },
            NOW,
        )?;
        assert_eq!(read, LoginResponse::CurrentBinding(Some(rotated)));
        let LoginResponse::Challenge(challenge) = reopened.dispatch(
            LoginRequest::IssueChallenge {
                account,
                purpose: ChallengePurpose::LoginAcceptance,
            },
            NOW,
        )?
        else {
            panic!("issue route must answer with a challenge");
        };
        let stale = challenge.sign(&old_key)?;
        assert!(
            reopened
                .dispatch(LoginRequest::VerifyChallenge { response: stale }, NOW + 1)
                .is_err()
        );
        Ok(())
    }

    fn opaque_authorizer(directory: &tempfile::TempDir) -> LoginAuthorizer {
        let database =
            Arc::new(Database::create(directory.path().join("id.redb")).expect("create store"));
        let store = LoginBindingStore::new(Arc::clone(&database)).expect("binding store");
        let accounts = OpaqueAccountStore::new(database).expect("account store");
        LoginAuthorizer::new(store, "id-login", 300)
            .expect("authorizer")
            .with_opaque(OpaqueServer::generate(), accounts)
    }

    /// Run the client and both registration routes.
    fn register(
        authorizer: &LoginAuthorizer,
        account: &AuthAccount,
        password: &[u8],
        id_key: &SigningKey,
        authority: Option<ChallengeResponse>,
    ) -> anyhow::Result<LoginResponse> {
        let (request, pending) = client_registration_start(password)?;
        let LoginResponse::OpaqueRegistrationResponse(response) = authorizer.dispatch(
            LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request,
            },
            NOW,
        )?
        else {
            panic!("registration start must answer with the OPRF response");
        };
        let upload = pending.finish(password, &response, id_key)?;
        authorizer.dispatch(
            LoginRequest::OpaqueRegistrationFinish {
                account: account.clone(),
                upload,
                authority,
            },
            NOW,
        )
    }

    /// Run the client and both login routes; the session token and
    /// the ID key the client unwrapped.
    fn login(
        authorizer: &LoginAuthorizer,
        account: &AuthAccount,
        password: &[u8],
    ) -> anyhow::Result<(String, SigningKey)> {
        let (request, pending) = client_login_start(password)?;
        let LoginResponse::OpaqueLoginStarted { handle, response } = authorizer.dispatch(
            LoginRequest::OpaqueLoginStart {
                account: account.clone(),
                request,
            },
            NOW,
        )?
        else {
            panic!("login start must answer with a handle and response");
        };
        let (finalization, unwrapper) = pending.finish(password, &response)?;
        let LoginResponse::OpaqueLoggedIn {
            session,
            wrapped_id_key,
        } = authorizer.dispatch(
            LoginRequest::OpaqueLoginFinish {
                handle,
                finalization,
            },
            NOW + 1,
        )?
        else {
            panic!("login finish must answer with a session");
        };
        Ok((session, unwrapper.unwrap_id_key(&wrapped_id_key)?))
    }

    fn enrol_with_session(
        authorizer: &LoginAuthorizer,
        session: String,
        account: &AuthAccount,
        key: &SigningKey,
        now: u64,
    ) -> anyhow::Result<LoginResponse> {
        let signed = SignedBinding::enrol(statement(account, key, 1), key)?;
        authorizer.dispatch(LoginRequest::EnrolWithSession { session, signed }, now)
    }

    #[test]
    fn opaque_register_login_and_enrol_from_the_session() -> anyhow::Result<()> {
        let directory = tempdir()?;
        let authorizer = opaque_authorizer(&directory);
        let key = SigningKey::from_bytes(&[9; 32]);
        let account = AuthAccount::opaque("alice")?;

        let registered = register(&authorizer, &account, b"correct horse", &key, None)?;
        assert_eq!(registered, LoginResponse::OpaqueRegistered);

        // The login hands back the wrapped key, and only the client's
        // password-derived key opens it.
        let (session, recovered) = login(&authorizer, &account, b"correct horse")?;
        assert_eq!(recovered.to_bytes(), key.to_bytes());
        assert!(login(&authorizer, &account, b"wrong password").is_err());

        // The server-held session enrols the first binding.
        let LoginResponse::Binding(stored) =
            enrol_with_session(&authorizer, session.clone(), &account, &key, NOW + 2)?
        else {
            panic!("session enrolment must answer with the stored binding");
        };
        assert_eq!(
            stored.statement.id_public_key,
            key.verifying_key().to_bytes()
        );

        // Sessions are single-use, and an invented one is refused.
        assert!(enrol_with_session(&authorizer, session, &account, &key, NOW + 3).is_err());
        assert!(
            enrol_with_session(&authorizer, "made-up".to_owned(), &account, &key, NOW + 3).is_err()
        );

        // A tampered finalization fails and consumes the handle.
        let (request, _pending) = client_login_start(b"correct horse")?;
        let LoginResponse::OpaqueLoginStarted { handle, .. } =
            authorizer.dispatch(LoginRequest::OpaqueLoginStart { account, request }, NOW)?
        else {
            panic!("login start must answer with a handle and response");
        };
        let forged = authorizer.dispatch(
            LoginRequest::OpaqueLoginFinish {
                handle: handle.clone(),
                finalization: vec![0; 64],
            },
            NOW + 1,
        );
        assert!(forged.is_err());
        let replay = authorizer.dispatch(
            LoginRequest::OpaqueLoginFinish {
                handle,
                finalization: vec![0; 64],
            },
            NOW + 1,
        );
        assert!(
            replay
                .unwrap_err()
                .to_string()
                .contains("unknown or expired")
        );
        Ok(())
    }

    #[test]
    fn re_registration_needs_a_password_replacement_challenge() -> anyhow::Result<()> {
        let directory = tempdir()?;
        let authorizer = opaque_authorizer(&directory);
        let key = SigningKey::from_bytes(&[9; 32]);
        let attacker_key = SigningKey::from_bytes(&[13; 32]);
        let account = AuthAccount::opaque("alice")?;
        register(&authorizer, &account, b"first password", &key, None)?;

        // Knowing the account name is not enough to replace the
        // record, bound or not.
        assert!(register(&authorizer, &account, b"hijack", &attacker_key, None).is_err());
        let (session, _) = login(&authorizer, &account, b"first password")?;
        let LoginResponse::Binding(stored) =
            enrol_with_session(&authorizer, session, &account, &key, NOW + 2)?
        else {
            panic!("session enrolment must answer with the stored binding");
        };
        assert!(register(&authorizer, &account, b"hijack", &attacker_key, None).is_err());

        // A challenge for another purpose does not authorise it.
        let LoginResponse::Challenge(acceptance) = authorizer.dispatch(
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::LoginAcceptance,
            },
            NOW,
        )?
        else {
            panic!("issue route must answer with a challenge");
        };
        let wrong_purpose = acceptance.sign(&key)?;
        assert!(
            register(
                &authorizer,
                &account,
                b"second password",
                &key,
                Some(wrong_purpose)
            )
            .is_err()
        );

        // A password-replacement challenge signed by the bound key
        // replaces the record.
        let LoginResponse::Challenge(replacement) = authorizer.dispatch(
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::PasswordReplacement,
            },
            NOW,
        )?
        else {
            panic!("issue route must answer with a challenge");
        };
        let authority = replacement.sign(&key)?;
        let replaced = register(
            &authorizer,
            &account,
            b"second password",
            &key,
            Some(authority),
        )?;
        assert_eq!(replaced, LoginResponse::OpaqueRegistered);
        assert!(login(&authorizer, &account, b"first password").is_err());
        let (_, recovered) = login(&authorizer, &account, b"second password")?;
        assert_eq!(recovered.to_bytes(), key.to_bytes());

        // The binding is untouched by a password change.
        let read = authorizer.dispatch(LoginRequest::Read { account }, NOW)?;
        assert_eq!(read, LoginResponse::CurrentBinding(Some(stored)));
        Ok(())
    }

    #[test]
    fn unknown_accounts_get_a_decoy_and_flows_expire() -> anyhow::Result<()> {
        let directory = tempdir()?;
        let authorizer = opaque_authorizer(&directory);
        let key = SigningKey::from_bytes(&[9; 32]);

        // An unknown account still gets a credential response; only
        // the client finds out that it does not verify.
        let nobody = AuthAccount::opaque("nobody")?;
        assert!(login(&authorizer, &nobody, b"anything").is_err());

        let account = AuthAccount::opaque("alice")?;
        register(&authorizer, &account, b"correct horse", &key, None)?;

        // A handle finished after the challenge lifetime is refused.
        let (request, pending) = client_login_start(b"correct horse")?;
        let LoginResponse::OpaqueLoginStarted { handle, response } = authorizer.dispatch(
            LoginRequest::OpaqueLoginStart {
                account: account.clone(),
                request,
            },
            NOW,
        )?
        else {
            panic!("login start must answer with a handle and response");
        };
        let (finalization, _) = pending.finish(b"correct horse", &response)?;
        let late = authorizer.dispatch(
            LoginRequest::OpaqueLoginFinish {
                handle,
                finalization,
            },
            NOW + 300,
        );
        assert!(late.is_err());

        // So is a session used after it expired (issued at NOW + 1).
        let (session, _) = login(&authorizer, &account, b"correct horse")?;
        assert!(enrol_with_session(&authorizer, session, &account, &key, NOW + 301).is_err());
        Ok(())
    }

    #[test]
    fn opaque_routes_need_an_opaque_server() -> anyhow::Result<()> {
        let directory = tempdir()?;
        let (authorizer, _) = authorizer(&directory);
        let (request, _pending) = client_login_start(b"correct horse")?;
        let refused = authorizer.dispatch(
            LoginRequest::OpaqueLoginStart {
                account: AuthAccount::opaque("alice")?,
                request,
            },
            NOW,
        );
        assert!(refused.unwrap_err().to_string().contains("not configured"));
        Ok(())
    }

    mod oidc {
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};

        use base64::Engine as _;
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use ed25519_dalek::SigningKey;
        use id_core::login_binding::AuthAccount;
        use id_core::oidc_login::{IdTokenPolicy, random_token};
        use ring::rand::SystemRandom;
        use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
        use serde_json::json;
        use sha2::{Digest as _, Sha256};
        use tempfile::tempdir;

        use super::{NOW, authorizer, enrol, enrol_with_session};
        use crate::login_authorizer::{LoginAuthorizer, LoginRequest, LoginResponse};
        use crate::oidc_relying_party::{OidcConfig, OidcProvider};

        const ISSUER: &str = "https://accounts.example";
        const CLIENT: &str = "id-client";
        const REDIRECT: &str = "https://id.example/login/oidc/callback";

        /// What the provider granted a code for.
        struct Grant {
            subject: String,
            nonce: String,
            code_challenge: String,
        }

        /// An in-process provider: it issues codes on "consent",
        /// checks PKCE at the token endpoint like a real one, and signs
        /// ES256 ID Tokens.
        struct FakeProvider {
            pair: EcdsaKeyPair,
            rng: SystemRandom,
            grants: Mutex<HashMap<String, Grant>>,
            exchanges: Mutex<usize>,
            nonce_override: Mutex<Option<String>>,
        }

        impl FakeProvider {
            fn new() -> Arc<Self> {
                let rng = SystemRandom::new();
                let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
                    .expect("generate key");
                let pair = EcdsaKeyPair::from_pkcs8(
                    &ECDSA_P256_SHA256_FIXED_SIGNING,
                    pkcs8.as_ref(),
                    &rng,
                )
                .expect("load key");
                Arc::new(Self {
                    pair,
                    rng,
                    grants: Mutex::new(HashMap::new()),
                    exchanges: Mutex::new(0),
                    nonce_override: Mutex::new(None),
                })
            }

            /// The user consents at the authorization URL; the code the
            /// provider redirects back with.
            fn consent(&self, authorization_url: &str, subject: &str) -> String {
                let (endpoint, query) = authorization_url.split_once('?').expect("query");
                assert_eq!(endpoint, "https://accounts.example/authorize");
                let params = form(query);
                assert_eq!(params["client_id"], CLIENT);
                assert_eq!(params["code_challenge_method"], "S256");
                let code = random_token();
                self.grants.lock().unwrap().insert(
                    code.clone(),
                    Grant {
                        subject: subject.to_owned(),
                        nonce: params["nonce"].clone(),
                        code_challenge: params["code_challenge"].clone(),
                    },
                );
                code
            }

            fn exchanges(&self) -> usize {
                *self.exchanges.lock().unwrap()
            }

            fn sign(&self, claims: &serde_json::Value) -> String {
                let header = json!({"alg": "ES256", "kid": "ec-1", "typ": "JWT"});
                let input = format!(
                    "{}.{}",
                    URL_SAFE_NO_PAD.encode(header.to_string()),
                    URL_SAFE_NO_PAD.encode(claims.to_string())
                );
                let signature = self
                    .pair
                    .sign(&self.rng, input.as_bytes())
                    .expect("sign token");
                format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature.as_ref()))
            }
        }

        struct Shared(Arc<FakeProvider>);

        impl OidcProvider for Shared {
            fn exchange_code(&self, body: &str) -> anyhow::Result<String> {
                *self.0.exchanges.lock().unwrap() += 1;
                let params = form(body);
                assert_eq!(params["grant_type"], "authorization_code");
                assert_eq!(params["redirect_uri"], REDIRECT);
                // Codes are single-use at the provider too.
                let Some(grant) = self.0.grants.lock().unwrap().remove(&params["code"]) else {
                    return Ok(json!({"error": "invalid_grant"}).to_string());
                };
                let challenge =
                    URL_SAFE_NO_PAD.encode(Sha256::digest(params["code_verifier"].as_bytes()));
                if challenge != grant.code_challenge {
                    return Ok(json!({"error": "invalid_grant"}).to_string());
                }
                let nonce = self
                    .0
                    .nonce_override
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or(grant.nonce);
                let token = self.0.sign(&json!({
                    "iss": ISSUER, "aud": CLIENT, "sub": grant.subject, "nonce": nonce,
                    "iat": NOW, "exp": NOW + 3600,
                }));
                Ok(
                    json!({"access_token": "opaque", "token_type": "Bearer", "id_token": token})
                        .to_string(),
                )
            }

            fn jwks(&self) -> anyhow::Result<String> {
                let point = self.0.pair.public_key().as_ref();
                Ok(json!({"keys": [{
                    "kty": "EC", "crv": "P-256", "kid": "ec-1", "use": "sig",
                    "x": URL_SAFE_NO_PAD.encode(&point[1..33]),
                    "y": URL_SAFE_NO_PAD.encode(&point[33..65]),
                }]})
                .to_string())
            }
        }

        /// Query or form parameters. The values these tests read are
        /// URL-safe tokens, except the redirect URI.
        fn form(text: &str) -> HashMap<String, String> {
            text.split('&')
                .filter_map(|pair| pair.split_once('='))
                .map(|(key, value)| {
                    let value = value
                        .replace("%3A", ":")
                        .replace("%2F", "/")
                        .replace("%2E", ".");
                    (key.to_owned(), value)
                })
                .collect()
        }

        fn config() -> OidcConfig {
            OidcConfig {
                authorization_endpoint: "https://accounts.example/authorize".to_owned(),
                redirect_uri: REDIRECT.to_owned(),
                policy: IdTokenPolicy {
                    issuer: ISSUER.to_owned(),
                    client_id: CLIENT.to_owned(),
                    leeway_secs: 60,
                },
            }
        }

        fn oidc_authorizer(directory: &tempfile::TempDir) -> (LoginAuthorizer, Arc<FakeProvider>) {
            let (authorizer, _) = authorizer(directory);
            let provider = FakeProvider::new();
            let authorizer = authorizer
                .with_oidc(config(), Box::new(Shared(Arc::clone(&provider))))
                .expect("oidc authorizer");
            (authorizer, provider)
        }

        fn start(authorizer: &LoginAuthorizer) -> (String, String) {
            let LoginResponse::OidcLoginStarted {
                authorization_url,
                state,
            } = authorizer
                .dispatch(LoginRequest::OidcLoginStart, NOW)
                .expect("start route")
            else {
                panic!("start must answer with the authorization URL");
            };
            (authorization_url, state)
        }

        fn finish(
            authorizer: &LoginAuthorizer,
            state: &str,
            code: &str,
            now: u64,
        ) -> anyhow::Result<LoginResponse> {
            authorizer.dispatch(
                LoginRequest::OidcLoginFinish {
                    state: state.to_owned(),
                    code: code.to_owned(),
                },
                now,
            )
        }

        /// A full login for `subject`: the session and the account.
        fn login(
            authorizer: &LoginAuthorizer,
            provider: &FakeProvider,
            subject: &str,
        ) -> (String, AuthAccount) {
            let (url, state) = start(authorizer);
            let code = provider.consent(&url, subject);
            let LoginResponse::OidcLoggedIn { session, account } =
                finish(authorizer, &state, &code, NOW + 1).expect("finish route")
            else {
                panic!("finish must answer with a session");
            };
            (session, account)
        }

        #[test]
        fn oidc_login_and_enrol_from_the_session() -> anyhow::Result<()> {
            let directory = tempdir()?;
            let (authorizer, provider) = oidc_authorizer(&directory);
            let key = SigningKey::from_bytes(&[9; 32]);

            let (url, state) = start(&authorizer);
            // The verifier stays on the server: only its hash leaves.
            assert!(url.contains("code_challenge="));
            assert!(!url.contains("code_verifier"));
            assert!(url.contains(&format!("state={state}")));
            let code = provider.consent(&url, "110169484474386276334");
            let LoginResponse::OidcLoggedIn { session, account } =
                finish(&authorizer, &state, &code, NOW + 1)?
            else {
                panic!("finish must answer with a session");
            };
            // The session names the (iss, sub) pointer and nothing more.
            assert_eq!(account, AuthAccount::oidc(ISSUER, "110169484474386276334")?);

            // The state is single-use: replaying the redirect is
            // refused before anything reaches the provider.
            let exchanges = provider.exchanges();
            let replay = finish(&authorizer, &state, &code, NOW + 1).unwrap_err();
            assert!(replay.to_string().contains("unknown or expired"));
            assert_eq!(provider.exchanges(), exchanges);

            let LoginResponse::Binding(stored) =
                enrol_with_session(&authorizer, session.clone(), &account, &key, NOW + 2)?
            else {
                panic!("session enrolment must answer with the stored binding");
            };
            assert_eq!(stored.statement.account, account);
            assert!(enrol_with_session(&authorizer, session, &account, &key, NOW + 3).is_err());
            Ok(())
        }

        #[test]
        fn oidc_finish_refuses_unknown_expired_and_mismatched_logins() -> anyhow::Result<()> {
            let directory = tempdir()?;
            let (authorizer, provider) = oidc_authorizer(&directory);

            // An invented state never reaches the provider.
            assert!(finish(&authorizer, "made-up", "code-0", NOW).is_err());
            assert_eq!(provider.exchanges(), 0);

            // A state used after the challenge lifetime is refused.
            let (url, state) = start(&authorizer);
            let code = provider.consent(&url, "alice");
            let expired = finish(&authorizer, &state, &code, NOW + 301).unwrap_err();
            assert!(expired.to_string().contains("unknown or expired"));
            assert_eq!(provider.exchanges(), 0);

            // A code granted to another login fails the PKCE check at
            // the provider (its verifier is not this login's), and the
            // state is consumed by the failed attempt.
            let (first_url, _first_state) = start(&authorizer);
            let (_, second_state) = start(&authorizer);
            let stolen = provider.consent(&first_url, "alice");
            let refused = finish(&authorizer, &second_state, &stolen, NOW + 1).unwrap_err();
            assert!(format!("{refused:#}").contains("invalid_grant"));
            assert!(
                finish(&authorizer, &second_state, &stolen, NOW + 1)
                    .unwrap_err()
                    .to_string()
                    .contains("unknown or expired")
            );

            // A token carrying another login's nonce is refused.
            let (url, state) = start(&authorizer);
            let code = provider.consent(&url, "alice");
            *provider.nonce_override.lock().unwrap() = Some("someone-elses-nonce".to_owned());
            let refused = finish(&authorizer, &state, &code, NOW + 1).unwrap_err();
            assert!(refused.to_string().contains("nonce"));
            *provider.nonce_override.lock().unwrap() = None;

            // An empty code is refused without a provider round trip.
            let (_, state) = start(&authorizer);
            let exchanges = provider.exchanges();
            assert!(finish(&authorizer, &state, "", NOW + 1).is_err());
            assert_eq!(provider.exchanges(), exchanges);
            Ok(())
        }

        #[test]
        fn an_oidc_login_cannot_replace_a_bound_key() -> anyhow::Result<()> {
            let directory = tempdir()?;
            let (authorizer, provider) = oidc_authorizer(&directory);
            let bound = SigningKey::from_bytes(&[9; 32]);
            let attacker = SigningKey::from_bytes(&[7; 32]);
            let account = AuthAccount::oidc(ISSUER, "alice")?;
            enrol(&authorizer, &account, &bound);

            // Logging in at the provider succeeds, but the session
            // cannot enrol over the existing binding (#5885
            // invariants 2 and 5).
            let (session, logged_in) = login(&authorizer, provider.as_ref(), "alice");
            assert_eq!(logged_in, account);
            assert!(
                enrol_with_session(&authorizer, session, &account, &attacker, NOW + 2).is_err()
            );
            let LoginResponse::CurrentBinding(Some(current)) =
                authorizer.dispatch(LoginRequest::Read { account }, NOW + 2)?
            else {
                panic!("the binding must still be there");
            };
            assert_eq!(
                current.statement.id_public_key,
                bound.verifying_key().to_bytes()
            );
            Ok(())
        }

        #[test]
        fn oidc_routes_need_a_relying_party() -> anyhow::Result<()> {
            let directory = tempdir()?;
            let (bare, _) = authorizer(&directory);
            let refused = bare.dispatch(LoginRequest::OidcLoginStart, NOW);
            assert!(refused.unwrap_err().to_string().contains("not configured"));

            let other = tempdir()?;
            let (plain, _) = authorizer(&other);
            let mut insecure = config();
            insecure.redirect_uri = "http://id.example/callback".to_owned();
            assert!(
                plain
                    .with_oidc(insecure, Box::new(Shared(FakeProvider::new())))
                    .is_err()
            );
            Ok(())
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use ed25519_dalek::SigningKey;
    use id_core::login_binding::{
        AuthAccount, AuthenticatedAccount, BindingStatement, ChallengePurpose, ChallengeResponse,
        CustodyProfile, SignedBinding,
    };
    use proptest::prelude::*;
    use redb::Database;
    use tempfile::tempdir;

    use super::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute, admit};
    use crate::login_binding::LoginBindingStore;

    fn arb_subject() -> impl Strategy<Value = String> {
        "[a-z0-9._-]{1,32}"
    }

    fn arb_purpose() -> impl Strategy<Value = ChallengePurpose> {
        prop_oneof![
            Just(ChallengePurpose::LoginAcceptance),
            Just(ChallengePurpose::PasswordReplacement),
        ]
    }

    fn make_statement(
        account: &AuthAccount,
        key: &SigningKey,
        generation: u64,
        prev: Option<[u8; 32]>,
    ) -> BindingStatement {
        BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [4; 32],
            generation,
            prev,
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn route_contract_and_route_of_invariants(
            sub in arb_subject(),
            handle in "[a-zA-Z0-9_-]{0,48}",
            state in "[a-zA-Z0-9_-]{0,48}",
            code in "[a-zA-Z0-9_-]{0,48}",
            purpose in arb_purpose(),
        ) {
            let account = AuthAccount::oidc("https://issuer.example", &sub).unwrap();
            let reqs = [
                (LoginRequest::Read { account: account.clone() }, LoginRoute::ReadBinding),
                (LoginRequest::IssueChallenge { account, purpose }, LoginRoute::IssueChallenge),
                (
                    LoginRequest::OpaqueLoginFinish { handle, finalization: Vec::new() },
                    LoginRoute::OpaqueLoginFinish,
                ),
                (LoginRequest::OidcLoginStart, LoginRoute::OidcLoginStart),
                (LoginRequest::OidcLoginFinish { state, code }, LoginRoute::OidcLoginFinish),
            ];
            for (req, expected) in reqs {
                let route = LoginAuthorizer::route_of(&req);
                prop_assert_eq!(route, expected);
                prop_assert!(matches!(route.method(), "GET" | "POST" | "PUT"));
                prop_assert!(route.path().starts_with("/login/"));
            }
        }

        #[test]
        fn admit_prunes_expired_and_enforces_cap(
            entries in prop::collection::vec(("[a-z0-9]{1,8}", any::<u64>()), 0..=24),
            now in any::<u64>(),
            cap in 0_usize..=16,
        ) {
            let mut map: HashMap<String, u64> = entries.into_iter().collect();
            let expected_live = map.values().filter(|&&exp| now < exp).count();
            let result = admit(&mut map, now, cap, |exp| *exp);

            prop_assert_eq!(map.len(), expected_live);
            prop_assert!(map.values().all(|&exp| now < exp));
            if expected_live < cap {
                prop_assert!(result.is_ok());
            } else {
                prop_assert!(result.is_err());
            }
        }

        #[test]
        fn enrol_read_challenge_verify_and_replay_rejection(
            sub in arb_subject(),
            key_bytes in prop::array::uniform32(any::<u8>()),
            now in 1_000_u64..=10_000_000_000_u64,
            ttl in 1_u64..=3_600_u64,
            purpose in arb_purpose(),
        ) {
            let dir = tempdir().unwrap();
            let db = Arc::new(Database::create(dir.path().join("id.redb")).unwrap());
            let store = LoginBindingStore::new(db).unwrap();
            let auth = LoginAuthorizer::new(store, "id-login", ttl).unwrap();

            let account = AuthAccount::oidc("https://issuer.example", &sub).unwrap();
            let key = SigningKey::from_bytes(&key_bytes);

            let before = auth
                .dispatch(LoginRequest::Read { account: account.clone() }, now)
                .unwrap();
            prop_assert_eq!(before, LoginResponse::CurrentBinding(None));

            let session = AuthenticatedAccount::from_verified_login(account.clone());
            let signed = SignedBinding::enrol(make_statement(&account, &key, 1, None), &key).unwrap();
            let enrolled = auth
                .dispatch(LoginRequest::Enrol { session, signed }, now)
                .unwrap();
            let LoginResponse::Binding(stored) = enrolled else {
                prop_assert!(false, "expected Binding response");
                return Ok(());
            };
            prop_assert_eq!(stored.statement.id_public_key, key.verifying_key().to_bytes());

            let after = auth
                .dispatch(LoginRequest::Read { account: account.clone() }, now)
                .unwrap();
            prop_assert_eq!(after, LoginResponse::CurrentBinding(Some(stored)));

            let issued = auth
                .dispatch(
                    LoginRequest::IssueChallenge {
                        account: account.clone(),
                        purpose,
                    },
                    now,
                )
                .unwrap();
            let LoginResponse::Challenge(challenge) = issued else {
                prop_assert!(false, "expected Challenge response");
                return Ok(());
            };

            let response = challenge.sign(&key).unwrap();
            let verified = auth
                .dispatch(
                    LoginRequest::VerifyChallenge {
                        response: response.clone(),
                    },
                    now,
                )
                .unwrap();
            prop_assert!(matches!(verified, LoginResponse::Verified(_)));

            // Single-use replay must fail closed.
            let replay = auth.dispatch(LoginRequest::VerifyChallenge { response }, now);
            prop_assert!(replay.is_err());
        }

        #[test]
        fn unknown_session_and_unconfigured_providers_fail_closed(
            session in "[a-zA-Z0-9_-]{0,64}",
            handle in "[a-zA-Z0-9_-]{0,64}",
            state in "[a-zA-Z0-9_-]{0,64}",
            code in "[a-zA-Z0-9_-]{0,64}",
            key_bytes in prop::array::uniform32(any::<u8>()),
            now in any::<u64>(),
        ) {
            let dir = tempdir().unwrap();
            let db = Arc::new(Database::create(dir.path().join("id.redb")).unwrap());
            let store = LoginBindingStore::new(db).unwrap();
            let auth = LoginAuthorizer::new(store, "id-login", 300).unwrap();

            let account = AuthAccount::oidc("https://issuer.example", "alice").unwrap();
            let key = SigningKey::from_bytes(&key_bytes);
            let signed = SignedBinding::enrol(make_statement(&account, &key, 1, None), &key).unwrap();

            prop_assert!(
                auth.dispatch(LoginRequest::EnrolWithSession { session, signed }, now)
                    .is_err(),
                "enrol with unknown session must fail"
            );
            prop_assert!(
                auth.dispatch(
                    LoginRequest::OpaqueLoginFinish {
                        handle,
                        finalization: Vec::new(),
                    },
                    now,
                )
                .is_err(),
                "opaque finish with unknown handle must fail"
            );
            prop_assert!(auth.dispatch(LoginRequest::OidcLoginStart, now).is_err());
            prop_assert!(
                auth.dispatch(LoginRequest::OidcLoginFinish { state, code }, now)
                    .is_err(),
                "oidc finish with unknown state must fail"
            );
        }
    }
}
