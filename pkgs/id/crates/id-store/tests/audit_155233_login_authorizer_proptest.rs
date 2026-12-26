#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::login_authorizer` (audit batch 2026-12-26T15:52:33Z).
//!
//! Covers:
//! - `LoginRoute` HTTP method/path contract uniqueness across all 12 routes
//! - `LoginAuthorizer::new` validation of audience and positive TTL
//! - Persistent enrol, read, challenge issuance, and single-use challenge verification
//! - Rejection of unconfigured OPAQUE/OIDC routes when not attached

use std::collections::BTreeSet;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingStatement, ChallengePurpose, ChallengeResponse,
    CustodyProfile, SignedBinding,
};
use id_store::login_authorizer::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute};
use id_store::login_binding::LoginBindingStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

const ALL_ROUTES: [LoginRoute; 12] = [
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

#[test]
fn all_login_routes_have_unique_method_path_pairs() {
    let mut seen = BTreeSet::new();
    for route in ALL_ROUTES {
        let method = route.method();
        let path = route.path();
        assert!(matches!(method, "GET" | "POST" | "PUT"));
        assert!(path.starts_with("/login/"));
        assert!(
            seen.insert((method, path)),
            "duplicate route contract: {method} {path}"
        );
    }
    assert_eq!(seen.len(), ALL_ROUTES.len());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn authorizer_rejects_zero_ttl_or_empty_audience(
        audience in "[a-z0-9.-]{1,24}",
        ttl in 1u64..=3600u64,
    ) {
        let dir = tempdir().unwrap();
        let db = Arc::new(Database::create(dir.path().join("id.redb")).unwrap());

        let store_zero = LoginBindingStore::new(Arc::clone(&db)).unwrap();
        prop_assert!(LoginAuthorizer::new(store_zero, &audience, 0).is_err());

        let store_empty = LoginBindingStore::new(Arc::clone(&db)).unwrap();
        prop_assert!(LoginAuthorizer::new(store_empty, "", ttl).is_err());

        let store_ok = LoginBindingStore::new(db).unwrap();
        let auth = LoginAuthorizer::new(store_ok, &audience, ttl).unwrap();
        prop_assert!(format!("{auth:?}").contains("LoginAuthorizer"));
    }

    #[test]
    fn enrol_read_and_single_use_challenge_roundtrip(
        sub in "[a-z0-9_-]{3,20}",
        seed in any::<[u8; 32]>(),
        now in 1_700_000_000u64..1_800_000_000u64,
        ttl in 30u64..=600u64,
    ) {
        let dir = tempdir().unwrap();
        let db = Arc::new(Database::create(dir.path().join("id.redb")).unwrap());
        let store = LoginBindingStore::new(db).unwrap();
        let auth = LoginAuthorizer::new(store, "id-login", ttl).unwrap();

        let account = AuthAccount::Oidc {
            issuer: "https://issuer.example".to_owned(),
            subject: sub,
        };
        let key = SigningKey::from_bytes(&seed);

        let before = auth
            .dispatch(LoginRequest::Read { account: account.clone() }, now)
            .unwrap();
        prop_assert_eq!(before, LoginResponse::CurrentBinding(None));

        let stmt = BindingStatement {
            id_public_key: key.verifying_key().to_bytes(),
            account: account.clone(),
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [7u8; 32],
            generation: 1,
            prev: None,
        };
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(stmt, &key).unwrap();

        let enrolled = auth
            .dispatch(LoginRequest::Enrol { session, signed }, now)
            .unwrap();
        let stored = match enrolled {
            LoginResponse::Binding(b) => b,
            other => {
                prop_assert!(false, "expected Binding, got {other:?}");
                unreachable!()
            }
        };

        let after = auth
            .dispatch(LoginRequest::Read { account: account.clone() }, now)
            .unwrap();
        prop_assert_eq!(after, LoginResponse::CurrentBinding(Some(stored)));

        let issued = auth
            .dispatch(
                LoginRequest::IssueChallenge {
                    account,
                    purpose: ChallengePurpose::SessionLogin,
                },
                now,
            )
            .unwrap();
        let challenge = match issued {
            LoginResponse::Challenge(c) => c,
            other => {
                prop_assert!(false, "expected Challenge, got {other:?}");
                unreachable!()
            }
        };

        let response = ChallengeResponse::sign(&challenge, &key).unwrap();
        let verified = auth
            .dispatch(
                LoginRequest::VerifyChallenge {
                    response: response.clone(),
                },
                now + 1,
            )
            .unwrap();
        prop_assert!(matches!(verified, LoginResponse::Verified(_)));

        let replay = auth.dispatch(LoginRequest::VerifyChallenge { response }, now + 1);
        prop_assert!(replay.is_err());

        let unconfigured_oidc = auth.dispatch(LoginRequest::OidcLoginStart, now + 1);
        prop_assert!(unconfigured_oidc.is_err());
    }
}
