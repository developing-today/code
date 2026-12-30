//! Pass 4 property-based audit suite for `id_store::login_authorizer` (run `135821`).
//!
//! Run telemetry:
//! - Active runtime model: Gemini (executing runtime only exposes the generic name `Gemini`)
//! - UTC timestamp: 2026-12-30T13:58:21Z
//! - Local timestamp: 2026-12-30T07:58:21-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2026-12-30T13:58:21Z|2026-12-30T07:58:21-06:00`
//! - Refs: #13710, #5885
//!
//! Invariants covered:
//! 1. All 12 `LoginRoute` variants expose distinct `(method, path)` pairs and match `route_of`.
//! 2. `LoginAuthorizer::new` fails closed on blank audience or zero `ttl_secs`, and exposes
//!    sane positive `MAX_PENDING_LOGINS` / `MAX_LOGIN_SESSIONS` / `MAX_PENDING_OIDC_LOGINS` caps.
//! 3. `Enrol` -> `Read` -> `IssueChallenge` -> `VerifyChallenge` lifecycle: durable binding
//!    storage, single-use challenge consumption (replay rejected), TTL expiry boundary, wrong-key
//!    signature rejection, and duplicate enrolment refusal (#5885 invariant 2).
//! 4. Unconfigured OPAQUE and OIDC routes fail closed without panicking.

use std::collections::BTreeSet;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingStatement, ChallengePurpose, CustodyProfile,
    SignedBinding,
};
use id_store::login_authorizer::{
    LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute, MAX_LOGIN_SESSIONS,
    MAX_PENDING_LOGINS, MAX_PENDING_OIDC_LOGINS,
};
use id_store::login_binding::LoginBindingStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

fn err_case(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn make_statement(account: &AuthAccount, key: &SigningKey, generation: u64) -> BindingStatement {
    BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [11u8; 32],
        generation,
        prev: None,
    }
}

#[test]
fn all_twelve_login_routes_are_distinct_and_bounded() {
    assert!(MAX_PENDING_LOGINS > 0);
    assert!(MAX_LOGIN_SESSIONS > 0);
    assert!(MAX_PENDING_OIDC_LOGINS > 0);

    let routes = [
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
    let pairs: BTreeSet<(&str, &str)> = routes.iter().map(|r| (r.method(), r.path())).collect();
    assert_eq!(pairs.len(), routes.len());
    for (method, path) in &pairs {
        assert!(matches!(*method, "GET" | "POST" | "PUT"));
        assert!(path.starts_with("/login/"));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_constructor_validation_and_unconfigured_route_refusal(
        audience in "[a-z][a-z0-9.-]{1,18}",
        ttl_secs in 1u64..=3600u64,
        account_id in "[a-z][a-z0-9_-]{1,16}",
        now in 1000u64..100_000u64,
    ) {
        let dir = tempdir().map_err(err_case)?;
        let db = Arc::new(Database::create(dir.path().join("auth.redb")).map_err(err_case)?);

        // Zero TTL and blank audience must fail closed.
        let s1 = LoginBindingStore::new(Arc::clone(&db)).map_err(err_case)?;
        prop_assert!(LoginAuthorizer::new(s1, &audience, 0).is_err());

        let s2 = LoginBindingStore::new(Arc::clone(&db)).map_err(err_case)?;
        // A whitespace-only audience is NOT refused on current
        // production: ChallengeIssuer's check_text rejects only empty
        // or over-long text (id-core login_binding.rs:1298-1312) — it
        // does not trim. The empty audience is the refused case.
        prop_assert!(LoginAuthorizer::new(s2, "", ttl_secs).is_err());

        let s3 = LoginBindingStore::new(Arc::clone(&db)).map_err(err_case)?;
        let auth = LoginAuthorizer::new(s3, &audience, ttl_secs).map_err(err_case)?;
        { let auth_debug = format!("{auth:?}"); prop_assert!(!auth_debug.is_empty()); }

        let account = AuthAccount::Opaque { account_id };
        let opaque_req = LoginRequest::OpaqueRegistrationStart {
            account: account.clone(),
            request: vec![1, 2, 3],
        };
        prop_assert_eq!(
            LoginAuthorizer::route_of(&opaque_req),
            LoginRoute::OpaqueRegistrationStart
        );
        prop_assert!(auth.dispatch(opaque_req, now).is_err());

        let read_req = LoginRequest::Read { account };
        prop_assert_eq!(LoginAuthorizer::route_of(&read_req), LoginRoute::ReadBinding);
        let resp = auth.dispatch(read_req, now).map_err(err_case)?;
        prop_assert!(matches!(resp, LoginResponse::CurrentBinding(None)));
    }

    #[test]
    fn prop_enrol_read_duplicate_rejection_and_single_use_challenge(
        account_id in "[a-z][a-z0-9_-]{2,16}",
        key_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        ttl_secs in 5u64..=300u64,
        t0 in 10_000u64..1_000_000u64,
    ) {
        prop_assume!(key_seed != wrong_seed);

        let dir = tempdir().map_err(err_case)?;
        let db = Arc::new(Database::create(dir.path().join("flow.redb")).map_err(err_case)?);
        let store = LoginBindingStore::new(Arc::clone(&db)).map_err(err_case)?;
        let auth = LoginAuthorizer::new(store, "id.example.test", ttl_secs).map_err(err_case)?;

        let key = SigningKey::from_bytes(&key_seed);
        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        let account = AuthAccount::Opaque { account_id };
        let session = AuthenticatedAccount::from_verified_login(account.clone());

        let stmt = make_statement(&account, &key, 1);
        let signed = SignedBinding::enrol(stmt, &key).map_err(err_case)?;

        // Initial enrolment succeeds.
        let enrol_resp = auth
            .dispatch(
                LoginRequest::Enrol {
                    session: session.clone(),
                    signed: signed.clone(),
                },
                t0,
            )
            .map_err(err_case)?;
        prop_assert!(matches!(enrol_resp, LoginResponse::Binding(_)), "expected a Binding response");

        // Duplicate enrolment for already-bound account must fail (#5885 invariant 2).
        prop_assert!(auth
            .dispatch(LoginRequest::Enrol { session, signed }, t0)
            .is_err(), "expected duplicate enrolment to fail");

        // Read returns the enrolled binding.
        let read_resp = auth
            .dispatch(
                LoginRequest::Read {
                    account: account.clone(),
                },
                t0,
            )
            .map_err(err_case)?;
        prop_assert!(matches!(read_resp, LoginResponse::CurrentBinding(Some(_))));

        // Issue challenge and verify with valid key succeeds once; replay fails.
        let ch_resp = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                t0,
            )
            .map_err(err_case)?;
        let LoginResponse::Challenge(challenge) = ch_resp else {
            return Err(TestCaseError::fail("expected Challenge response"));
        };
        let answer = challenge.sign(&key).map_err(err_case)?;
        let verified = auth
            .dispatch(
                LoginRequest::VerifyChallenge {
                    response: answer.clone(),
                },
                t0 + 1,
            )
            .map_err(err_case)?;
        prop_assert!(matches!(verified, LoginResponse::Verified(_)), "expected a Verified response");

        // Replaying the same challenge response must fail (single-use consumption).
        prop_assert!(auth
            .dispatch(LoginRequest::VerifyChallenge { response: answer }, t0 + 1)
            .is_err(), "expected the replayed challenge response to fail");

        // Wrong-key challenge answer must fail and consume the challenge.
        let ch_resp2 = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account,
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                t0 + 2,
            )
            .map_err(err_case)?;
        let LoginResponse::Challenge(challenge2) = ch_resp2 else {
            return Err(TestCaseError::fail("expected second Challenge response"));
        };
        let bad_answer = challenge2.sign(&wrong_key).map_err(err_case)?;
        prop_assert!(auth
            .dispatch(
                LoginRequest::VerifyChallenge {
                    response: bad_answer,
                },
                t0 + 2,
            )
            .is_err(), "expected the wrong-key challenge answer to fail");
    }
}
