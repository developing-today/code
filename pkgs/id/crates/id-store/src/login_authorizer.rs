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

use std::sync::Mutex;

use anyhow::Result;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingRegistry, Challenge, ChallengeIssuer,
    ChallengePurpose, ChallengeResponse, NoRecoveryThreshold, RecoveryThreshold, SignedBinding,
    StoredBinding, VerifiedChallenge,
};

use crate::login_binding::LoginBindingStore;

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
}

impl LoginRoute {
    /// The HTTP method a transport mounts this route under.
    pub const fn method(&self) -> &'static str {
        match self {
            Self::EnrolBinding | Self::IssueChallenge | Self::VerifyChallenge => "POST",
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
}

/// The authorizer: the login-binding store plus the challenge issuer
/// for one audience, behind the route dispatch above.
pub struct LoginAuthorizer {
    store: LoginBindingStore,
    issuer: Mutex<ChallengeIssuer>,
    recovery: Box<dyn RecoveryThreshold + Send + Sync>,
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
        })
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
        }
    }

    fn registry_snapshot(&self) -> Result<BindingRegistry> {
        self.store.registry_snapshot(self.recovery.as_ref())
    }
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
        CustodyProfile, SignedBinding,
    };
    use redb::Database;
    use tempfile::tempdir;

    use super::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute};
    use crate::login_binding::LoginBindingStore;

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
        let authorizer =
            LoginAuthorizer::new(store, "id-login", 300).expect("authorizer");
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
        assert_eq!(LoginRoute::VerifyChallenge.path(), "/login/challenges/verify");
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
        assert_eq!(stored.statement.id_public_key, key.verifying_key().to_bytes());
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
                    device_key: SigningKey::from_bytes(&[5; 32])
                        .verifying_key()
                        .to_bytes(),
                    scope: vec!["world:alpha:read".to_owned()],
                },
            },
            NOW,
        )?
        else {
            panic!("issue route must answer with a challenge");
        };
        let response = challenge.sign(&key)?;
        let LoginResponse::Verified(verified) = authorizer.dispatch(
            LoginRequest::VerifyChallenge { response },
            NOW + 1,
        )?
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
        let refused = authorizer.dispatch(
            LoginRequest::VerifyChallenge { response: forged },
            NOW + 1,
        );
        assert!(matches!(
            refused.unwrap_err().downcast_ref::<BindingError>(),
            Some(BindingError::BadSignature { .. })
        ));
        // The failed attempt consumed the challenge: even the right
        // key cannot answer it now.
        let response = challenge.sign(&key)?;
        let replay = authorizer.dispatch(
            LoginRequest::VerifyChallenge { response },
            NOW + 2,
        );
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
        assert!(reopened
            .dispatch(LoginRequest::VerifyChallenge { response: stale }, NOW + 1)
            .is_err());
        Ok(())
    }
}
