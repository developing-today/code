//! Property-based audit suite for [`id_store::login_authorizer`] (#13710, #4405, #22021).
//!
//! Validates:
//! 1. `LoginRoute` transport contract bijection (`method()`, `path()`, `route_of()`) and positive
//!    admission caps (`MAX_PENDING_LOGINS`, `MAX_LOGIN_SESSIONS`, `MAX_PENDING_OIDC_LOGINS`).
//! 2. `LoginAuthorizer::new` fail-closed validation of empty audiences and zero TTLs, plus
//!    non-panicking `Debug` formatting.
//! 3. `Enrol` / `Read` persistence across authorizer instances sharing a `redb` store, and
//!    fail-closed refusal of duplicate enrolment (`BindingError::AlreadyBound`).
//! 4. `IssueChallenge` / `VerifyChallenge` round-trips, single-use replay rejection
//!    (`BindingError::UnknownChallenge`), and TTL expiry enforcement.
//! 5. Wrong-key signature rejection and single-use challenge consumption on failed verification.
//! 6. Fail-closed refusal of unconfigured OPAQUE/OIDC routes and unknown `EnrolWithSession` tokens.

use std::collections::BTreeSet;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use redb::Database;

use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingError, BindingStatement, ChallengePurpose,
    CustodyProfile, SignedBinding,
};
use id_store::login_authorizer::{
    LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute, MAX_LOGIN_SESSIONS,
    MAX_PENDING_LOGINS, MAX_PENDING_OIDC_LOGINS,
};
use id_store::login_binding::LoginBindingStore;

fn make_statement(account: &AuthAccount, key: &SigningKey, generation: u64) -> BindingStatement {
    BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [4_u8; 32],
        generation,
        prev: None,
    }
}

fn open_authorizer(
    dir: &tempfile::TempDir,
    audience: &str,
    ttl_secs: u64,
) -> Result<(LoginAuthorizer, Arc<Database>), TestCaseError> {
    let path = dir.path().join("login_audit.redb");
    let db = Arc::new(
        Database::create(&path)
            .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?,
    );
    let store = LoginBindingStore::new(Arc::clone(&db))
        .map_err(|err| TestCaseError::fail(format!("LoginBindingStore::new failed: {err}")))?;
    let auth = LoginAuthorizer::new(store, audience, ttl_secs)
        .map_err(|err| TestCaseError::fail(format!("LoginAuthorizer::new failed: {err}")))?;
    Ok((auth, db))
}

fn arb_account() -> impl Strategy<Value = AuthAccount> {
    prop_oneof![
        "[a-z][a-z0-9_-]{1,14}".prop_filter_map("valid opaque account", |name| {
            AuthAccount::opaque(&name).ok()
        }),
        ("[a-z]{2,10}", "[a-z0-9_-]{1,14}").prop_filter_map(
            "valid oidc account",
            |(host, sub)| AuthAccount::oidc(&format!("https://{host}.example"), &sub).ok(),
        ),
    ]
}

fn arb_purpose() -> impl Strategy<Value = ChallengePurpose> {
    prop_oneof![
        Just(ChallengePurpose::LoginAcceptance),
        Just(ChallengePurpose::PasswordReplacement),
    ]
}

proptest! {
    #[test]
    fn prop_login_route_contract_and_route_of_bijection(
        account in arb_account(),
        handle in "[a-z0-9_-]{1,16}",
        code in "[a-z0-9_-]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        prop_assert!(MAX_PENDING_LOGINS > 0);
        prop_assert!(MAX_LOGIN_SESSIONS > 0);
        prop_assert!(MAX_PENDING_OIDC_LOGINS > 0);

        let all_routes = [
            LoginRoute::EnrolBinding,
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
        let mut pairs = BTreeSet::new();
        for route in all_routes {
            let method = route.method();
            let path = route.path();
            prop_assert!(matches!(method, "GET" | "POST" | "PUT"));
            prop_assert!(path.starts_with("/login/"));
            prop_assert!(pairs.insert((method, path)));
        }
        prop_assert_eq!(pairs.len(), all_routes.len());

        let key = SigningKey::from_bytes(&[11_u8; 32]);
        let signed = SignedBinding::enrol(make_statement(&account, &key, 1), &key)
            .map_err(|err| TestCaseError::fail(format!("SignedBinding::enrol failed: {err}")))?;
        let session = AuthenticatedAccount::from_verified_login(account.clone());

        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::Enrol {
                session,
                signed: signed.clone(),
            }),
            LoginRoute::EnrolBinding
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::Update {
                signed: signed.clone(),
            }),
            LoginRoute::UpdateBinding
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::Read {
                account: account.clone(),
            }),
            LoginRoute::ReadBinding
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::LoginAcceptance,
            }),
            LoginRoute::IssueChallenge
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request: payload.clone(),
            }),
            LoginRoute::OpaqueRegistrationStart
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::OpaqueLoginStart {
                account,
                request: payload.clone(),
            }),
            LoginRoute::OpaqueLoginStart
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::OpaqueLoginFinish {
                handle: handle.clone(),
                finalization: payload,
            }),
            LoginRoute::OpaqueLoginFinish
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::OidcLoginStart),
            LoginRoute::OidcLoginStart
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::OidcLoginFinish {
                state: handle.clone(),
                code,
            }),
            LoginRoute::OidcLoginFinish
        );
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::EnrolWithSession {
                session: handle,
                signed,
            }),
            LoginRoute::EnrolWithSession
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    #[test]
    fn prop_constructor_rejects_empty_audience_and_zero_ttl(
        audience in "[a-z][a-z0-9._-]{1,20}",
        ttl_secs in 1_u64..=86_400_u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let path = dir.path().join("ctor.redb");
        let db = Arc::new(
            Database::create(&path)
                .map_err(|err| TestCaseError::fail(format!("Database::create failed: {err}")))?,
        );

        let store_empty_aud = LoginBindingStore::new(Arc::clone(&db))
            .map_err(|err| TestCaseError::fail(format!("store failed: {err}")))?;
        prop_assert!(LoginAuthorizer::new(store_empty_aud, "", ttl_secs).is_err());

        let store_zero_ttl = LoginBindingStore::new(Arc::clone(&db))
            .map_err(|err| TestCaseError::fail(format!("store failed: {err}")))?;
        prop_assert!(LoginAuthorizer::new(store_zero_ttl, &audience, 0).is_err());

        let store_ok = LoginBindingStore::new(Arc::clone(&db))
            .map_err(|err| TestCaseError::fail(format!("store failed: {err}")))?;
        let auth = LoginAuthorizer::new(store_ok, &audience, ttl_secs)
            .map_err(|err| TestCaseError::fail(format!("valid new failed: {err}")))?;
        let dbg = format!("{auth:?}");
        prop_assert!(dbg.contains("LoginAuthorizer"));
        prop_assert!(dbg.contains(&format!("ttl_secs: {ttl_secs}")), "expected the asserted condition to hold");
    }

    #[test]
    fn prop_enrol_read_persistence_and_second_enrol_refusal(
        account in arb_account(),
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        now in 1_u64..=2_000_000_000_u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let (auth, db) = open_authorizer(&dir, "id-login-audit", 300)?;

        // Unbound account: Read returns None, IssueChallenge returns NotBound.
        let initial = auth
            .dispatch(
                LoginRequest::Read {
                    account: account.clone(),
                },
                now,
            )
            .map_err(|err| TestCaseError::fail(format!("initial Read failed: {err}")))?;
        prop_assert_eq!(initial, LoginResponse::CurrentBinding(None));

        let unbound_challenge = auth.dispatch(
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::LoginAcceptance,
            },
            now,
        );
        match unbound_challenge {
            Err(err) => prop_assert!(matches!(
                err.downcast_ref::<BindingError>(),
                Some(BindingError::NotBound)
            )),
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected NotBound for unbound account, got {other:?}"
                )));
            }
        }

        // First enrolment succeeds.
        let key = SigningKey::from_bytes(&key_seed);
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(make_statement(&account, &key, 1), &key)
            .map_err(|err| TestCaseError::fail(format!("enrol sign failed: {err}")))?;
        let enrolled = auth
            .dispatch(LoginRequest::Enrol { session, signed }, now)
            .map_err(|err| TestCaseError::fail(format!("Enrol failed: {err}")))?;
        let LoginResponse::Binding(stored) = enrolled else {
            return Err(TestCaseError::fail("Enrol must return LoginResponse::Binding"));
        };
        prop_assert_eq!(stored.statement.id_public_key, key.verifying_key().to_bytes());

        // Fresh authorizer over the same DB observes the persisted binding.
        let store2 = LoginBindingStore::new(Arc::clone(&db))
            .map_err(|err| TestCaseError::fail(format!("second store failed: {err}")))?;
        let auth2 = LoginAuthorizer::new(store2, "id-login-audit", 300)
            .map_err(|err| TestCaseError::fail(format!("second authorizer failed: {err}")))?;
        let persisted = auth2
            .dispatch(
                LoginRequest::Read {
                    account: account.clone(),
                },
                now,
            )
            .map_err(|err| TestCaseError::fail(format!("persisted Read failed: {err}")))?;
        prop_assert_eq!(persisted, LoginResponse::CurrentBinding(Some(stored.clone())));

        // Second enrolment over the same account is refused with AlreadyBound.
        let other_key = SigningKey::from_bytes(&other_seed);
        let dup_session = AuthenticatedAccount::from_verified_login(account.clone());
        let dup_signed = SignedBinding::enrol(make_statement(&account, &other_key, 1), &other_key)
            .map_err(|err| TestCaseError::fail(format!("dup sign failed: {err}")))?;
        let dup_result = auth.dispatch(
            LoginRequest::Enrol {
                session: dup_session,
                signed: dup_signed,
            },
            now,
        );
        match dup_result {
            Err(err) => prop_assert!(matches!(
                err.downcast_ref::<BindingError>(),
                Some(BindingError::AlreadyBound)
            )),
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected AlreadyBound on second enrol, got {other:?}"
                )));
            }
        }

        // Stored binding remains unchanged.
        let after_dup = auth
            .dispatch(LoginRequest::Read { account }, now)
            .map_err(|err| TestCaseError::fail(format!("Read after dup failed: {err}")))?;
        prop_assert_eq!(after_dup, LoginResponse::CurrentBinding(Some(stored)));
    }

    #[test]
    fn prop_challenge_issue_verify_single_use_and_expiry_boundary(
        account in arb_account(),
        key_seed in any::<[u8; 32]>(),
        purpose in arb_purpose(),
        ttl_secs in 2_u64..=3600_u64,
        now in 1_u64..=1_000_000_000_u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let (auth, _) = open_authorizer(&dir, "id-login-challenge", ttl_secs)?;

        let key = SigningKey::from_bytes(&key_seed);
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(make_statement(&account, &key, 1), &key)
            .map_err(|err| TestCaseError::fail(format!("enrol sign failed: {err}")))?;
        let _ = auth
            .dispatch(LoginRequest::Enrol { session, signed }, now)
            .map_err(|err| TestCaseError::fail(format!("Enrol failed: {err}")))?;

        // Issue and verify before expiry.
        let issued = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: purpose.clone(),
                },
                now,
            )
            .map_err(|err| TestCaseError::fail(format!("IssueChallenge failed: {err}")))?;
        let LoginResponse::Challenge(challenge) = issued else {
            return Err(TestCaseError::fail("IssueChallenge must return Challenge"));
        };
        let response = challenge
            .sign(&key)
            .map_err(|err| TestCaseError::fail(format!("challenge.sign failed: {err}")))?;
        let verified = auth
            .dispatch(LoginRequest::VerifyChallenge { response }, now.saturating_add(1))
            .map_err(|err| TestCaseError::fail(format!("VerifyChallenge failed: {err}")))?;
        let LoginResponse::Verified(ver) = verified else {
            return Err(TestCaseError::fail("VerifyChallenge must return Verified"));
        };
        prop_assert_eq!(ver.signer, key.verifying_key().to_bytes());
        prop_assert_eq!(&ver.challenge.account, &account);
        prop_assert_eq!(&ver.challenge.purpose, &purpose);

        // Single-use replay is rejected with UnknownChallenge.
        let replay = auth.dispatch(LoginRequest::VerifyChallenge { response }, now.saturating_add(1));
        match replay {
            Err(err) => prop_assert!(matches!(
                err.downcast_ref::<BindingError>(),
                Some(BindingError::UnknownChallenge)
            )),
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected UnknownChallenge on replay, got {other:?}"
                )));
            }
        }

        // Fresh challenge verified at/past now + ttl_secs is rejected as expired.
        let issued2 = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account,
                    purpose,
                },
                now,
            )
            .map_err(|err| TestCaseError::fail(format!("second IssueChallenge failed: {err}")))?;
        let LoginResponse::Challenge(challenge2) = issued2 else {
            return Err(TestCaseError::fail("second IssueChallenge must return Challenge"));
        };
        let response2 = challenge2
            .sign(&key)
            .map_err(|err| TestCaseError::fail(format!("second challenge.sign failed: {err}")))?;
        let expired = auth.dispatch(
            LoginRequest::VerifyChallenge { response: response2 },
            now.saturating_add(ttl_secs).saturating_add(1),
        );
        prop_assert!(expired.is_err());
    }

    #[test]
    fn prop_wrong_key_signature_rejected_and_consumes_challenge(
        account in arb_account(),
        bound_seed in any::<[u8; 32]>(),
        flip_byte in 1_u8..=255_u8,
        now in 1_u64..=1_000_000_000_u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let (auth, _) = open_authorizer(&dir, "id-login-wrong-key", 300)?;

        let bound_key = SigningKey::from_bytes(&bound_seed);
        let mut attacker_seed = bound_seed;
        attacker_seed[0] ^= flip_byte;
        let attacker_key = SigningKey::from_bytes(&attacker_seed);

        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(make_statement(&account, &bound_key, 1), &bound_key)
            .map_err(|err| TestCaseError::fail(format!("enrol sign failed: {err}")))?;
        let _ = auth
            .dispatch(LoginRequest::Enrol { session, signed }, now)
            .map_err(|err| TestCaseError::fail(format!("Enrol failed: {err}")))?;

        let issued = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account,
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                now,
            )
            .map_err(|err| TestCaseError::fail(format!("IssueChallenge failed: {err}")))?;
        let LoginResponse::Challenge(challenge) = issued else {
            return Err(TestCaseError::fail("IssueChallenge must return Challenge"));
        };

        let bad_resp = challenge
            .sign(&attacker_key)
            .map_err(|err| TestCaseError::fail(format!("attacker sign failed: {err}")))?;
        prop_assert!(
            auth.dispatch(
                LoginRequest::VerifyChallenge { response: bad_resp },
                now.saturating_add(1),
            )
            .is_err()
        , "expected the asserted condition to hold");

        // Even the genuine key cannot reuse the consumed challenge.
        let good_resp = challenge
            .sign(&bound_key)
            .map_err(|err| TestCaseError::fail(format!("bound sign failed: {err}")))?;
        let retry = auth.dispatch(
            LoginRequest::VerifyChallenge { response: good_resp },
            now.saturating_add(2),
        );
        match retry {
            Err(err) => prop_assert!(matches!(
                err.downcast_ref::<BindingError>(),
                Some(BindingError::UnknownChallenge)
            )),
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected UnknownChallenge after failed attempt, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn prop_unconfigured_opaque_oidc_and_unknown_session_fail_closed(
        account in arb_account(),
        token in "[a-zA-Z0-9_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..=16),
        now in 1_u64..=1_000_000_000_u64,
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let (auth, _) = open_authorizer(&dir, "id-login-unconfigured", 300)?;

        prop_assert!(
            auth.dispatch(
                LoginRequest::OpaqueRegistrationStart {
                    account: account.clone(),
                    request: payload.clone(),
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");
        prop_assert!(
            auth.dispatch(
                LoginRequest::OpaqueLoginStart {
                    account: account.clone(),
                    request: payload.clone(),
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");
        prop_assert!(
            auth.dispatch(
                LoginRequest::OpaqueLoginFinish {
                    handle: token.clone(),
                    finalization: payload,
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");
        prop_assert!(auth.dispatch(LoginRequest::OidcLoginStart, now).is_err());
        prop_assert!(
            auth.dispatch(
                LoginRequest::OidcLoginFinish {
                    state: token.clone(),
                    code: "code-123".to_owned(),
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");

        let key = SigningKey::from_bytes(&[23_u8; 32]);
        let signed = SignedBinding::enrol(make_statement(&account, &key, 1), &key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        prop_assert!(
            auth.dispatch(
                LoginRequest::EnrolWithSession {
                    session: token,
                    signed,
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");

        let read = auth
            .dispatch(LoginRequest::Read { account }, now)
            .map_err(|err| TestCaseError::fail(format!("Read failed: {err}")))?;
        prop_assert_eq!(read, LoginResponse::CurrentBinding(None));
    }
}
