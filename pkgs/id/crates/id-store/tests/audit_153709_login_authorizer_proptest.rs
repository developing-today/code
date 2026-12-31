//! Property-based tests for `id_store::login_authorizer` (issue #13710).
//!
//! Covers `LoginRoute` method/path/`route_of` contract, constructor validation,
//! `Debug` formatting, `Enrol`/`Read`/`IssueChallenge`/`VerifyChallenge`
//! lifecycle, single-use challenge consumption, TTL expiry boundary, wrong-key
//! rejection, `#5885` invariant 2 (no duplicate enrolment for bound accounts),
//! and unconfigured OPAQUE/OIDC/session refusals.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::Arc;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingStatement, ChallengePurpose, CustodyProfile,
    SignedBinding,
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
        recovery_commitment: [7_u8; 32],
        generation,
        prev: None,
    }
}

fn purpose_strategy() -> impl Strategy<Value = ChallengePurpose> {
    prop_oneof![
        Just(ChallengePurpose::LoginAcceptance),
        Just(ChallengePurpose::PasswordReplacement),
    ]
}

fn make_authorizer(
    audience: &str,
    ttl_secs: u64,
) -> (tempfile::TempDir, anyhow::Result<LoginAuthorizer>) {
    let dir = tempdir().unwrap();
    let db = Arc::new(Database::create(dir.path().join("login.redb")).unwrap());
    let store = LoginBindingStore::new(db).unwrap();
    let auth = LoginAuthorizer::new(store, audience, ttl_secs);
    (dir, auth)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn route_contract_and_constructor_bounds_hold(
        audience in "[a-z0-9-]{1,20}",
        ttl_secs in 1_u64..=3600_u64,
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
        for route in all_routes {
            prop_assert!(matches!(route.method(), "GET" | "POST" | "PUT"));
            prop_assert!(route.path().starts_with("/login/"));
        }

        // Zero TTL and empty audience are rejected.
        let (_d1, zero_ttl) = make_authorizer(&audience, 0);
        prop_assert!(zero_ttl.is_err());
        let (_d2, empty_aud) = make_authorizer("", ttl_secs);
        prop_assert!(empty_aud.is_err());

        // Valid config succeeds and Debug reports unconfigured OPAQUE/OIDC cleanly.
        let (_d3, ok_auth) = make_authorizer(&audience, ttl_secs);
        let auth = ok_auth.unwrap();
        let dbg_text = format!("{auth:?}");
        prop_assert!(dbg_text.contains("LoginAuthorizer"));
        prop_assert!(dbg_text.contains("opaque: false"));
        prop_assert!(dbg_text.contains("oidc: false"));
    }

    #[test]
    fn enrol_read_challenge_verify_and_expiry_invariants(
        username in "[a-z][a-z0-9_-]{1,14}",
        key_a_byte in 1_u8..=120_u8,
        key_b_byte in 121_u8..=250_u8,
        now in 1_000_000_u64..2_000_000_u64,
        ttl_secs in 10_u64..=600_u64,
        purpose in purpose_strategy(),
        verify_offset in 0_u64..=5_u64,
    ) {
        let (_dir, auth_res) = make_authorizer("id-login-audit", ttl_secs);
        let auth = auth_res.unwrap();
        let account = AuthAccount::opaque(&username).unwrap();
        let key_a = SigningKey::from_bytes(&[key_a_byte; 32]);
        let key_b = SigningKey::from_bytes(&[key_b_byte; 32]);

        // 1. Unbound account: Read returns None, IssueChallenge is refused.
        let read_req = LoginRequest::Read {
            account: account.clone(),
        };
        prop_assert_eq!(LoginAuthorizer::route_of(&read_req), LoginRoute::ReadBinding);
        prop_assert_eq!(
            auth.dispatch(read_req, now).unwrap(),
            LoginResponse::CurrentBinding(None)
        );
        prop_assert!(
            auth.dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: purpose.clone(),
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");

        // 2. Enrol first binding succeeds; duplicate enrolment is refused (#5885 inv 2).
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(make_statement(&account, &key_a, 1), &key_a).unwrap();
        let enrol_req = LoginRequest::Enrol {
            session: session.clone(),
            signed: signed.clone(),
        };
        prop_assert_eq!(
            LoginAuthorizer::route_of(&enrol_req),
            LoginRoute::EnrolBinding
        );
        let enrolled = auth.dispatch(enrol_req, now).unwrap();
        let LoginResponse::Binding(stored) = enrolled else {
            prop_assert!(false, "expected LoginResponse::Binding");
            return Ok(());
        };
        // By reference: `stored` is moved into CurrentBinding below, and
        // prop_assert_eq! on the field would partially move it (E0382).
        prop_assert_eq!(&stored.statement.account, &account);
        prop_assert_eq!(
            auth.dispatch(
                LoginRequest::Read {
                    account: account.clone(),
                },
                now,
            )
            .unwrap(),
            LoginResponse::CurrentBinding(Some(stored))
        );
        prop_assert!(
            auth.dispatch(
                LoginRequest::Enrol {
                    session,
                    signed: signed.clone(),
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");

        // 3. Issue and verify challenge within TTL; replay must fail (single-use).
        let LoginResponse::Challenge(challenge) = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: purpose.clone(),
                },
                now,
            )
            .unwrap()
        else {
            prop_assert!(false, "expected LoginResponse::Challenge");
            return Ok(());
        };
        let response = challenge.sign(&key_a).unwrap();
        let verify_time = now.saturating_add(verify_offset);
        let verified = auth
            .dispatch(
                LoginRequest::VerifyChallenge {
                    response: response.clone(),
                },
                verify_time,
            )
            .unwrap();
        prop_assert!(matches!(verified, LoginResponse::Verified(_)));
        // Replay of the consumed challenge fails.
        prop_assert!(
            auth.dispatch(LoginRequest::VerifyChallenge { response }, verify_time)
                .is_err()
        , "expected the asserted condition to hold");

        // 4. Wrong-key signature fails and consumes the challenge.
        let LoginResponse::Challenge(ch_wrong) = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: purpose.clone(),
                },
                now,
            )
            .unwrap()
        else {
            prop_assert!(false, "expected Challenge");
            return Ok(());
        };
        let bad_resp = ch_wrong.sign(&key_b).unwrap();
        prop_assert!(
            auth.dispatch(LoginRequest::VerifyChallenge { response: bad_resp }, now)
                .is_err()
        , "expected the asserted condition to hold");
        // Even with the right key afterwards, the consumed challenge cannot be reused.
        let late_good = ch_wrong.sign(&key_a).unwrap();
        prop_assert!(
            auth.dispatch(LoginRequest::VerifyChallenge { response: late_good }, now)
                .is_err()
        , "expected the asserted condition to hold");

        // 5. Expired challenge at now + ttl_secs is rejected.
        let LoginResponse::Challenge(ch_exp) = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose,
                },
                now,
            )
            .unwrap()
        else {
            prop_assert!(false, "expected Challenge");
            return Ok(());
        };
        let exp_resp = ch_exp.sign(&key_a).unwrap();
        prop_assert!(
            auth.dispatch(
                LoginRequest::VerifyChallenge { response: exp_resp },
                now.saturating_add(ttl_secs),
            )
            .is_err()
        , "expected the asserted condition to hold");

        // 6. Unconfigured OPAQUE / OIDC / unknown session routes fail cleanly.
        prop_assert!(
            auth.dispatch(LoginRequest::OidcLoginStart, now).is_err()
        );
        prop_assert!(
            auth.dispatch(
                LoginRequest::OidcLoginFinish {
                    state: "unknown".to_owned(),
                    code: "code".to_owned(),
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");
        prop_assert!(
            auth.dispatch(
                LoginRequest::OpaqueLoginStart {
                    account,
                    request: vec![1, 2, 3],
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");
        prop_assert!(
            auth.dispatch(
                LoginRequest::EnrolWithSession {
                    session: "no-such-session".to_owned(),
                    signed,
                },
                now,
            )
            .is_err()
        , "expected the asserted condition to hold");
    }
}
