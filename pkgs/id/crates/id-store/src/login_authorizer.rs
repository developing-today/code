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
//! | POST   | `/login/session/bindings`       | enrol from a login session |
//!
//! A transport decodes its wire format into a [`LoginRequest`], calls
//! [`LoginAuthorizer::dispatch`], and encodes the [`LoginResponse`].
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
use crate::opaque_accounts::OpaqueAccountStore;

/// The most OPAQUE logins that may be between start and finish at once.
pub const MAX_PENDING_LOGINS: usize = 1024;

/// The most unused login sessions held at once.
pub const MAX_LOGIN_SESSIONS: usize = 1024;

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
    /// Enrol the first binding for the account a login session
    /// authenticated. The session is consumed by the attempt.
    EnrolWithSession {
        /// The token [`LoginResponse::OpaqueLoggedIn`] returned.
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
    sessions: Mutex<HashMap<String, LoginSession>>,
}

/// The authorizer: the login-binding store plus the challenge issuer
/// for one audience, behind the route dispatch above.
pub struct LoginAuthorizer {
    store: LoginBindingStore,
    issuer: Mutex<ChallengeIssuer>,
    recovery: Box<dyn RecoveryThreshold + Send + Sync>,
    ttl_secs: u64,
    opaque: Option<OpaqueLogin>,
}

impl std::fmt::Debug for LoginAuthorizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoginAuthorizer")
            .field("ttl_secs", &self.ttl_secs)
            .field("opaque", &self.opaque.is_some())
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
            opaque: None,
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
            sessions: Mutex::new(HashMap::new()),
        });
        self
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
            LoginRequest::EnrolWithSession { session, signed } => {
                let opaque = self.opaque()?;
                let entry = opaque.sessions.lock().map_err(poisoned)?.remove(&session);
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
        let session = random_token();
        let mut sessions = opaque.sessions.lock().map_err(poisoned)?;
        admit(&mut sessions, now, MAX_LOGIN_SESSIONS, |entry| {
            entry.expires_at
        })?;
        sessions.insert(
            session.clone(),
            LoginSession {
                account: authenticated,
                expires_at: now.saturating_add(self.ttl_secs),
            },
        );
        drop(sessions);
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
}
