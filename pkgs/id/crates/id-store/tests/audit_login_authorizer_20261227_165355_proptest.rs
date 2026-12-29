//! Property-based audit tests for `id_store::login_authorizer`.
//!
//! Covers constructor validation and `LoginRoute` `(method, path)` bijection,
//! unbound-account fail-closed challenge refusal and enrol/read round-trips,
//! single-use and expiry enforcement for ID-key challenges, unconfigured
//! OPAQUE/OIDC route and unknown-session rejection, and key rotation +
//! persistence across `Database::open` reopen.

use std::collections::BTreeSet;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingError, BindingStatement, ChallengePurpose,
    CustodyProfile, SignedBinding,
};
use id_store::login_authorizer::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute};
use id_store::login_binding::LoginBindingStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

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
        recovery_commitment: [4u8; 32],
        generation,
        prev,
    }
}

fn open_authorizer(
    dir: &tempfile::TempDir,
    audience: &str,
    ttl_secs: u64,
) -> Result<(LoginAuthorizer, std::path::PathBuf), TestCaseError> {
    let path = dir.path().join("login-audit.redb");
    let db = Database::create(&path)
        .map(Arc::new)
        .map_err(|_| TestCaseError::fail("failed to create redb database"))?;
    let store = LoginBindingStore::new(db)
        .map_err(|_| TestCaseError::fail("failed to create LoginBindingStore"))?;
    let auth = LoginAuthorizer::new(store, audience, ttl_secs)
        .map_err(|_| TestCaseError::fail("failed to construct valid LoginAuthorizer"))?;
    Ok((auth, path))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_authorizer_constructor_validation_and_route_bijection(
        audience in "[a-z][a-z0-9_-]{1,16}",
        ttl_secs in 1u64..=3600u64,
    ) {
        let dir = tempdir().map_err(|_| TestCaseError::fail("tempdir failed"))?;

        // Empty audience fails closed.
        let path_a = dir.path().join("empty-aud.redb");
        let db_a = Database::create(&path_a)
            .map(Arc::new)
            .map_err(|_| TestCaseError::fail("create db failed"))?;
        let store_a = LoginBindingStore::new(db_a)
            .map_err(|_| TestCaseError::fail("store failed"))?;
        prop_assert!(LoginAuthorizer::new(store_a, "", ttl_secs).is_err());

        // Zero TTL fails closed.
        let path_b = dir.path().join("zero-ttl.redb");
        let db_b = Database::create(&path_b)
            .map(Arc::new)
            .map_err(|_| TestCaseError::fail("create db failed"))?;
        let store_b = LoginBindingStore::new(db_b)
            .map_err(|_| TestCaseError::fail("store failed"))?;
        prop_assert!(LoginAuthorizer::new(store_b, &audience, 0).is_err());

        // All 12 LoginRoute variants have valid HTTP methods and unique (method, path) pairs.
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
        let mut seen = BTreeSet::new();
        for route in all_routes {
            let method = route.method();
            let path = route.path();
            prop_assert!(matches!(method, "GET" | "PUT" | "POST"));
            prop_assert!(path.starts_with("/login/"));
            prop_assert!(seen.insert((method, path)));
        }
        prop_assert_eq!(seen.len(), 12);
        prop_assert_eq!(
            LoginAuthorizer::route_of(&LoginRequest::OidcLoginStart),
            LoginRoute::OidcLoginStart
        );
    }

    #[test]
    fn prop_unbound_account_refuses_challenge_and_enrol_read_roundtrip(
        account_name in "[a-z][a-z0-9_-]{1,12}",
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        now in 1_000u64..=2_000_000_000u64,
        ttl_secs in 10u64..=3600u64,
    ) {
        let dir = tempdir().map_err(|_| TestCaseError::fail("tempdir failed"))?;
        let (auth, _) = open_authorizer(&dir, "id-login", ttl_secs)?;
        let account = AuthAccount::opaque(&account_name)
            .map_err(|_| TestCaseError::fail("valid account name rejected"))?;
        let key = SigningKey::from_bytes(&key_seed);
        let other = SigningKey::from_bytes(&other_seed);

        // Unbound account reads as None and refuses challenge issuance.
        let read_none = auth
            .dispatch(
                LoginRequest::Read {
                    account: account.clone(),
                },
                now,
            )
            .map_err(|_| TestCaseError::fail("read unbound account failed"))?;
        prop_assert_eq!(read_none, LoginResponse::CurrentBinding(None));

        let refused = auth.dispatch(
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::LoginAcceptance,
            },
            now,
        );
        let Err(refused_err) = refused else {
            return Err(TestCaseError::fail("unbound IssueChallenge must fail"));
        };
        prop_assert!(matches!(
            refused_err.downcast_ref::<BindingError>(),
            Some(BindingError::NotBound)
        ));

        // Enrol binding and verify Read round-trip.
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(make_statement(&account, &key, 1, None), &key)
            .map_err(|_| TestCaseError::fail("sign enrolment failed"))?;
        let enrolled = auth
            .dispatch(LoginRequest::Enrol { session, signed }, now)
            .map_err(|_| TestCaseError::fail("enrol dispatch failed"))?;
        let LoginResponse::Binding(stored) = enrolled else {
            return Err(TestCaseError::fail("expected Binding response"));
        };
        prop_assert_eq!(stored.statement.id_public_key, key.verifying_key().to_bytes());

        let read_some = auth
            .dispatch(
                LoginRequest::Read {
                    account: account.clone(),
                },
                now,
            )
            .map_err(|_| TestCaseError::fail("read bound account failed"))?;
        prop_assert_eq!(read_some, LoginResponse::CurrentBinding(Some(stored.clone())));

        // Second enrolment with another key fails closed with AlreadyBound.
        let second_session = AuthenticatedAccount::from_verified_login(account.clone());
        let second_signed =
            SignedBinding::enrol(make_statement(&account, &other, 1, None), &other)
                .map_err(|_| TestCaseError::fail("sign second enrolment failed"))?;
        let dup_res = auth.dispatch(
            LoginRequest::Enrol {
                session: second_session,
                signed: second_signed,
            },
            now,
        );
        let Err(dup_err) = dup_res else {
            return Err(TestCaseError::fail("duplicate enrolment must fail"));
        };
        prop_assert!(matches!(
            dup_err.downcast_ref::<BindingError>(),
            Some(BindingError::AlreadyBound)
        ));

        // Original binding remains intact.
        let read_after = auth
            .dispatch(LoginRequest::Read { account }, now)
            .map_err(|_| TestCaseError::fail("read after dup failed"))?;
        prop_assert_eq!(read_after, LoginResponse::CurrentBinding(Some(stored)));
    }

    #[test]
    fn prop_challenge_issue_verify_single_use_and_expiry(
        account_name in "[a-z][a-z0-9_-]{1,12}",
        key_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        now in 1_000u64..=1_900_000_000u64,
        ttl_secs in 20u64..=600u64,
        offset_ratio in 0u64..19u64,
    ) {
        prop_assume!(key_seed != wrong_seed);
        let dir = tempdir().map_err(|_| TestCaseError::fail("tempdir failed"))?;
        let (auth, _) = open_authorizer(&dir, "id-login", ttl_secs)?;
        let account = AuthAccount::opaque(&account_name)
            .map_err(|_| TestCaseError::fail("valid account name rejected"))?;
        let key = SigningKey::from_bytes(&key_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);

        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(make_statement(&account, &key, 1, None), &key)
            .map_err(|_| TestCaseError::fail("sign enrolment failed"))?;
        let _ = auth
            .dispatch(LoginRequest::Enrol { session, signed }, now)
            .map_err(|_| TestCaseError::fail("enrol failed"))?;

        // Valid issue + verify + single-use replay rejection.
        let issued = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                now,
            )
            .map_err(|_| TestCaseError::fail("issue challenge failed"))?;
        let LoginResponse::Challenge(challenge) = issued else {
            return Err(TestCaseError::fail("expected Challenge response"));
        };
        let response = challenge
            .sign(&key)
            .map_err(|_| TestCaseError::fail("sign challenge failed"))?;
        let verified_res = auth
            .dispatch(
                LoginRequest::VerifyChallenge { response },
                now.saturating_add(offset_ratio),
            )
            .map_err(|_| TestCaseError::fail("verify valid challenge failed"))?;
        let LoginResponse::Verified(verified) = verified_res else {
            return Err(TestCaseError::fail("expected Verified response"));
        };
        prop_assert_eq!(verified.signer, key.verifying_key().to_bytes());
        prop_assert_eq!(&verified.challenge.account, &account);

        let replay = auth.dispatch(
            LoginRequest::VerifyChallenge { response },
            now.saturating_add(offset_ratio),
        );
        let Err(replay_err) = replay else {
            return Err(TestCaseError::fail("replayed challenge must fail"));
        };
        prop_assert!(matches!(
            replay_err.downcast_ref::<BindingError>(),
            Some(BindingError::UnknownChallenge)
        ));

        // Wrong signer fails and consumes the challenge.
        let issued_bad = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                now,
            )
            .map_err(|_| TestCaseError::fail("issue second challenge failed"))?;
        let LoginResponse::Challenge(ch_bad) = issued_bad else {
            return Err(TestCaseError::fail("expected Challenge response"));
        };
        let bad_resp = ch_bad
            .sign(&wrong_key)
            .map_err(|_| TestCaseError::fail("sign with wrong key failed"))?;
        prop_assert!(
            auth.dispatch(LoginRequest::VerifyChallenge { response: bad_resp }, now + 1)
                .is_err()
        , "expected the asserted condition to hold");
        let good_late = ch_bad
            .sign(&key)
            .map_err(|_| TestCaseError::fail("sign with good key failed"))?;
        let consumed = auth.dispatch(
            LoginRequest::VerifyChallenge { response: good_late },
            now + 1,
        );
        let Err(consumed_err) = consumed else {
            return Err(TestCaseError::fail("consumed challenge must fail"));
        };
        prop_assert!(matches!(
            consumed_err.downcast_ref::<BindingError>(),
            Some(BindingError::UnknownChallenge)
        ));

        // Expired challenge fails closed.
        let issued_exp = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account,
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                now,
            )
            .map_err(|_| TestCaseError::fail("issue third challenge failed"))?;
        let LoginResponse::Challenge(ch_exp) = issued_exp else {
            return Err(TestCaseError::fail("expected Challenge response"));
        };
        let exp_resp = ch_exp
            .sign(&key)
            .map_err(|_| TestCaseError::fail("sign expiring challenge failed"))?;
        prop_assert!(
            auth.dispatch(
                LoginRequest::VerifyChallenge { response: exp_resp },
                now.saturating_add(ttl_secs).saturating_add(1),
            )
            .is_err()
        , "expected the asserted condition to hold");
    }

    #[test]
    fn prop_unconfigured_opaque_and_oidc_routes_and_unknown_sessions_fail_closed(
        account_name in "[a-z][a-z0-9_-]{1,12}",
        token in "[a-zA-Z0-9_-]{1,24}",
        state in "[a-zA-Z0-9_-]{1,24}",
        code in "[a-zA-Z0-9_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..=32),
        key_seed in any::<[u8; 32]>(),
        now in 1_000u64..=2_000_000_000u64,
    ) {
        let dir = tempdir().map_err(|_| TestCaseError::fail("tempdir failed"))?;
        let (auth, _) = open_authorizer(&dir, "id-login", 300)?;
        let account = AuthAccount::opaque(&account_name)
            .map_err(|_| TestCaseError::fail("valid account name rejected"))?;
        let key = SigningKey::from_bytes(&key_seed);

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
            auth.dispatch(LoginRequest::OidcLoginFinish { state, code }, now)
                .is_err()
        , "expected the asserted condition to hold");

        let signed = SignedBinding::enrol(make_statement(&account, &key, 1, None), &key)
            .map_err(|_| TestCaseError::fail("sign enrolment failed"))?;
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
            .map_err(|_| TestCaseError::fail("read failed"))?;
        prop_assert_eq!(read, LoginResponse::CurrentBinding(None));
    }

    #[test]
    fn prop_key_rotation_update_and_reopen_persistence(
        account_name in "[a-z][a-z0-9_-]{1,12}",
        old_seed in any::<[u8; 32]>(),
        new_seed in any::<[u8; 32]>(),
        now in 1_000u64..=1_900_000_000u64,
    ) {
        prop_assume!(old_seed != new_seed);
        let dir = tempdir().map_err(|_| TestCaseError::fail("tempdir failed"))?;
        let (auth, path) = open_authorizer(&dir, "id-login", 300)?;
        let account = AuthAccount::opaque(&account_name)
            .map_err(|_| TestCaseError::fail("valid account name rejected"))?;
        let old_key = SigningKey::from_bytes(&old_seed);
        let new_key = SigningKey::from_bytes(&new_seed);

        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(make_statement(&account, &old_key, 1, None), &old_key)
            .map_err(|_| TestCaseError::fail("sign enrolment failed"))?;
        let enrolled = auth
            .dispatch(LoginRequest::Enrol { session, signed }, now)
            .map_err(|_| TestCaseError::fail("enrol failed"))?;
        let LoginResponse::Binding(first) = enrolled else {
            return Err(TestCaseError::fail("expected Binding response"));
        };

        let next = make_statement(&account, &new_key, 2, Some(first.statement_hash));
        let update_signed = SignedBinding::update(next, &new_key, &old_key)
            .map_err(|_| TestCaseError::fail("sign update failed"))?;
        let rotated_res = auth
            .dispatch(
                LoginRequest::Update {
                    signed: update_signed,
                },
                now,
            )
            .map_err(|_| TestCaseError::fail("update dispatch failed"))?;
        let LoginResponse::Binding(rotated) = rotated_res else {
            return Err(TestCaseError::fail("expected Binding response on update"));
        };
        prop_assert_eq!(
            rotated.statement.id_public_key,
            new_key.verifying_key().to_bytes()
        );
        drop(auth);

        // Reopen database from disk and confirm rotated binding persists.
        let reopened_db = Database::open(&path)
            .map(Arc::new)
            .map_err(|_| TestCaseError::fail("reopen db failed"))?;
        let reopened_store = LoginBindingStore::new(reopened_db)
            .map_err(|_| TestCaseError::fail("reopen store failed"))?;
        let reopened_auth = LoginAuthorizer::new(reopened_store, "id-login", 300)
            .map_err(|_| TestCaseError::fail("reopen authorizer failed"))?;

        let read = reopened_auth
            .dispatch(
                LoginRequest::Read {
                    account: account.clone(),
                },
                now,
            )
            .map_err(|_| TestCaseError::fail("read after reopen failed"))?;
        prop_assert_eq!(read, LoginResponse::CurrentBinding(Some(rotated)));

        // Challenge verifies against new_key and rejects old_key.
        let issued = reopened_auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account,
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                now,
            )
            .map_err(|_| TestCaseError::fail("issue after reopen failed"))?;
        let LoginResponse::Challenge(ch) = issued else {
            return Err(TestCaseError::fail("expected Challenge response"));
        };
        let resp = ch
            .sign(&new_key)
            .map_err(|_| TestCaseError::fail("sign with new key failed"))?;
        let verified = reopened_auth
            .dispatch(LoginRequest::VerifyChallenge { response: resp }, now + 1)
            .map_err(|_| TestCaseError::fail("verify with new key failed"))?;
        let LoginResponse::Verified(v) = verified else {
            return Err(TestCaseError::fail("expected Verified response"));
        };
        prop_assert_eq!(v.signer, new_key.verifying_key().to_bytes());
    }
}
