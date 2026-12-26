//! Property-based audit tests for `id_store::login_authorizer` (slice 094116).
//!
//! Validates route contract uniqueness, constructor fail-closed validation,
//! unconfigured OPAQUE/OIDC route refusal, single-use challenge lifecycle,
//! duplicate enrolment rejection, and durable binding persistence across
//! authorizer restarts over redb.
//!
//! Refs #5885, #5888, #13710, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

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

fn make_statement(account: &AuthAccount, key: &SigningKey, generation: u64) -> BindingStatement {
    BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [7u8; 32],
        generation,
        prev: None,
    }
}

#[test]
fn all_twelve_routes_have_distinct_method_and_path_pairs() {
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
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn constructor_rejects_zero_ttl_and_blank_audience(
        audience in "[a-z0-9.-]{1,16}",
        ttl in 1u64..=86_400u64,
    ) {
        let dir = tempdir().unwrap();
        let db = Arc::new(Database::create(dir.path().join("ctor.redb")).unwrap());
        let store = LoginBindingStore::new(Arc::clone(&db)).unwrap();
        prop_assert!(LoginAuthorizer::new(store, &audience, 0).is_err());

        let store2 = LoginBindingStore::new(Arc::clone(&db)).unwrap();
        prop_assert!(LoginAuthorizer::new(store2, "", ttl).is_err());

        let store3 = LoginBindingStore::new(db).unwrap();
        let ok = LoginAuthorizer::new(store3, &audience, ttl);
        prop_assert!(ok.is_ok());
    }

    #[test]
    fn enrol_persists_blocks_duplicate_and_enforces_single_use_challenge_ttl(
        acct_name in "[a-z][a-z0-9_-]{2,12}",
        key1_seed in prop::array::uniform32(any::<u8>()),
        key2_seed in prop::array::uniform32(any::<u8>()),
        now in 1_700_000_000u64..=1_900_000_000u64,
        ttl in 2u64..=3_600u64,
        unknown_token in "[a-zA-Z0-9_-]{1,24}",
    ) {
        prop_assume!(key1_seed != key2_seed);
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("auth_prop.redb");
        let db = Arc::new(Database::create(&db_path).unwrap());
        let store = LoginBindingStore::new(Arc::clone(&db)).unwrap();
        let authorizer = LoginAuthorizer::new(store, "https://id.example", ttl).unwrap();

        let account = AuthAccount::opaque(&acct_name).unwrap();
        let key1 = SigningKey::from_bytes(&key1_seed);
        let key2 = SigningKey::from_bytes(&key2_seed);

        // Unconfigured OPAQUE/OIDC routes and unknown sessions fail closed.
        prop_assert!(
            authorizer
                .dispatch(LoginRequest::OidcLoginStart, now)
                .is_err(),
            "oidc start must be refused"
        );
        prop_assert!(
            authorizer
                .dispatch(
                    LoginRequest::OpaqueLoginStart {
                        account: account.clone(),
                        request: vec![1, 2, 3],
                    },
                    now,
                )
                .is_err(),
            "opaque start must be refused"
        );
        let signed_unknown = SignedBinding::enrol(make_statement(&account, &key1, 1), &key1).unwrap();
        prop_assert!(
            authorizer
                .dispatch(
                    LoginRequest::EnrolWithSession {
                        session: unknown_token,
                        signed: signed_unknown,
                    },
                    now,
                )
                .is_err(),
            "enrolment with an unknown session must be refused"
        );

        // Unbound account reads None and refuses challenge issuance.
        prop_assert_eq!(
            authorizer
                .dispatch(LoginRequest::Read { account: account.clone() }, now)
                .unwrap(),
            LoginResponse::CurrentBinding(None)
        );
        let unbound_err = authorizer
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                now,
            )
            .unwrap_err();
        prop_assert!(matches!(
            unbound_err.downcast_ref::<BindingError>(),
            Some(BindingError::NotBound)
        ));

        // Enrol succeeds and persists across a fresh LoginAuthorizer over the same DB.
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let signed = SignedBinding::enrol(make_statement(&account, &key1, 1), &key1).unwrap();
        let enrol_req = LoginRequest::Enrol { session, signed };
        prop_assert_eq!(LoginAuthorizer::route_of(&enrol_req), LoginRoute::EnrolBinding);
        let LoginResponse::Binding(stored) = authorizer.dispatch(enrol_req, now).unwrap() else {
            panic!("expected LoginResponse::Binding");
        };

        let store_reopened = LoginBindingStore::new(Arc::clone(&db)).unwrap();
        let authorizer2 = LoginAuthorizer::new(store_reopened, "https://id.example", ttl).unwrap();
        prop_assert_eq!(
            authorizer2
                .dispatch(LoginRequest::Read { account: account.clone() }, now)
                .unwrap(),
            LoginResponse::CurrentBinding(Some(stored))
        );

        // Second enrolment on an already-bound account is rejected with AlreadyBound.
        let dup_session = AuthenticatedAccount::from_verified_login(account.clone());
        let dup_signed = SignedBinding::enrol(make_statement(&account, &key2, 1), &key2).unwrap();
        let dup_err = authorizer2
            .dispatch(
                LoginRequest::Enrol {
                    session: dup_session,
                    signed: dup_signed,
                },
                now,
            )
            .unwrap_err();
        prop_assert!(matches!(
            dup_err.downcast_ref::<BindingError>(),
            Some(BindingError::AlreadyBound)
        ));

        // Issued challenge verifies once before expiry and fails on replay.
        let LoginResponse::Challenge(challenge) = authorizer2
            .dispatch(
                LoginRequest::IssueChallenge {
                    account: account.clone(),
                    purpose: ChallengePurpose::LoginAcceptance,
                },
                now,
            )
            .unwrap()
        else {
            panic!("expected LoginResponse::Challenge");
        };
        let response = challenge.sign(&key1).unwrap();
        let verified = authorizer2.dispatch(
            LoginRequest::VerifyChallenge {
                response: response.clone(),
            },
            now.saturating_add(1),
        );
        prop_assert!(matches!(verified, Ok(LoginResponse::Verified(_))));

        // Replay of the exact same challenge response must fail (single-use).
        prop_assert!(
            authorizer2
                .dispatch(
                    LoginRequest::VerifyChallenge { response },
                    now.saturating_add(1),
                )
                .is_err(),
            "challenge replay must be refused"
        );

        // A challenge presented at or past expiry (now + ttl) must fail.
        let LoginResponse::Challenge(exp_challenge) = authorizer2
            .dispatch(
                LoginRequest::IssueChallenge {
                    account,
                    purpose: ChallengePurpose::PasswordReplacement,
                },
                now,
            )
            .unwrap()
        else {
            panic!("expected LoginResponse::Challenge");
        };
        let exp_response = exp_challenge.sign(&key1).unwrap();
        prop_assert!(
            authorizer2
                .dispatch(
                    LoginRequest::VerifyChallenge {
                        response: exp_response,
                    },
                    now.saturating_add(ttl).saturating_add(1),
                )
                .is_err(),
            "expired challenge must be refused"
        );
    }
}
