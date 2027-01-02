//! Property-based audit tests for [`id_store::login_authorizer`]
//! (`Refs #13710`, `Refs #5885`, `Refs #5888`, `Refs #4405`).
//!
//! Strictly additive integration tests covering route/constant contracts,
//! `LoginAuthorizer::new` validation, enrolment/read/duplicate-enrolment
//! invariants, fail-closed unconfigured OPAQUE/OIDC routes, unknown session
//! rejection, and challenge issuance for bound vs. unbound accounts.

use std::collections::BTreeSet;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingError, BindingStatement, ChallengePurpose,
    CustodyProfile, SignedBinding,
};
use id_store::login_authorizer::{
    LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute, MAX_LOGIN_SESSIONS,
    MAX_PENDING_LOGINS, MAX_PENDING_OIDC_LOGINS,
};
use id_store::login_binding::LoginBindingStore;
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

fn make_authorizer(
    audience: &str,
    ttl_secs: u64,
) -> Result<(tempfile::TempDir, LoginAuthorizer), TestCaseError> {
    let Ok(dir) = tempdir() else {
        return Err(TestCaseError::fail("failed to create tempdir"));
    };
    let path = dir.path().join("id.redb");
    let Ok(db) = Database::create(&path) else {
        return Err(TestCaseError::fail("failed to create redb database"));
    };
    let Ok(store) = LoginBindingStore::new(Arc::new(db)) else {
        return Err(TestCaseError::fail("failed to create LoginBindingStore"));
    };
    let Ok(auth) = LoginAuthorizer::new(store, audience, ttl_secs) else {
        return Err(TestCaseError::fail("failed to create LoginAuthorizer"));
    };
    Ok((dir, auth))
}

fn make_statement(
    account: &AuthAccount,
    key: &SigningKey,
    recovery_commitment: [u8; 32],
    generation: u64,
) -> BindingStatement {
    BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment,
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

#[test]
fn constants_and_route_table_are_unique_and_well_formed() {
    assert_eq!(MAX_PENDING_LOGINS, 1024);
    assert_eq!(MAX_LOGIN_SESSIONS, 1024);
    assert_eq!(MAX_PENDING_OIDC_LOGINS, 1024);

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
    let mut pairs = BTreeSet::new();
    for route in routes {
        assert!(matches!(route.method(), "GET" | "POST" | "PUT"));
        assert!(route.path().starts_with("/login/"));
        assert!(pairs.insert((route.method(), route.path())));
    }
    assert_eq!(pairs.len(), routes.len());

    assert_eq!(
        LoginAuthorizer::route_of(&LoginRequest::OidcLoginStart),
        LoginRoute::OidcLoginStart
    );
    assert_eq!(
        LoginAuthorizer::route_of(&LoginRequest::OidcLoginFinish {
            state: String::from("s"),
            code: String::from("c"),
        }),
        LoginRoute::OidcLoginFinish
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn new_rejects_zero_ttl_and_empty_audience(
        audience in "[a-z][a-z0-9_-]{1,16}",
        ttl_secs in 1u64..=3600u64,
    ) {
        let Ok(dir) = tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let path = dir.path().join("id.redb");
        let Ok(db) = Database::create(&path) else {
            return Err(TestCaseError::fail("failed to create redb database"));
        };
        let Ok(store) = LoginBindingStore::new(Arc::new(db)) else {
            return Err(TestCaseError::fail("failed to create LoginBindingStore"));
        };
        prop_assert!(LoginAuthorizer::new(store, &audience, 0).is_err());

        let Ok(dir2) = tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let path2 = dir2.path().join("id.redb");
        let Ok(db2) = Database::create(&path2) else {
            return Err(TestCaseError::fail("failed to create redb database"));
        };
        let Ok(store2) = LoginBindingStore::new(Arc::new(db2)) else {
            return Err(TestCaseError::fail("failed to create LoginBindingStore"));
        };
        prop_assert!(LoginAuthorizer::new(store2, "", ttl_secs).is_err());

        let (_dir3, auth) = make_authorizer(&audience, ttl_secs)?;
        let dbg = format!("{auth:?}");
        prop_assert!(dbg.contains("LoginAuthorizer"));
    }

    #[test]
    fn enrol_read_and_duplicate_enrol_rejection(
        acct_name in "[a-z][a-z0-9_-]{1,16}",
        key_a_bytes in any::<[u8; 32]>(),
        key_b_bytes in any::<[u8; 32]>(),
        recovery in any::<[u8; 32]>(),
        now in 1_000_000u64..=2_000_000_000u64,
    ) {
        prop_assume!(key_a_bytes != key_b_bytes);
        let (_dir, auth) = make_authorizer("id-login", 300)?;
        let Ok(account) = AuthAccount::opaque(&acct_name) else {
            return Err(TestCaseError::fail("valid account name should parse"));
        };
        let key_a = SigningKey::from_bytes(&key_a_bytes);
        let key_b = SigningKey::from_bytes(&key_b_bytes);

        // Unbound account reads as None and refuses challenge issuance.
        let read_req = LoginRequest::Read {
            account: account.clone(),
        };
        prop_assert_eq!(LoginAuthorizer::route_of(&read_req), LoginRoute::ReadBinding);
        let Ok(read_resp) = auth.dispatch(read_req, now) else {
            return Err(TestCaseError::fail("read on unbound account must succeed"));
        };
        prop_assert_eq!(read_resp, LoginResponse::CurrentBinding(None));

        let issue_err = auth.dispatch(
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::LoginAcceptance,
            },
            now,
        );
        let Err(err) = issue_err else {
            return Err(TestCaseError::fail("challenge on unbound account must fail"));
        };
        prop_assert!(matches!(
            err.downcast_ref::<BindingError>(),
            Some(BindingError::NotBound)
        ));

        // First enrolment succeeds and persists.
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let Ok(signed_a) = SignedBinding::enrol(
            make_statement(&account, &key_a, recovery, 1),
            &key_a,
        ) else {
            return Err(TestCaseError::fail("enrolment signing must succeed"));
        };
        let Ok(enrol_resp) = auth.dispatch(
            LoginRequest::Enrol {
                session,
                signed: signed_a,
            },
            now,
        ) else {
            return Err(TestCaseError::fail("first enrolment must succeed"));
        };
        let LoginResponse::Binding(stored) = enrol_resp else {
            return Err(TestCaseError::fail("enrol must return LoginResponse::Binding"));
        };
        prop_assert_eq!(stored.statement.id_public_key, key_a.verifying_key().to_bytes());

        let Ok(read_after) = auth.dispatch(
            LoginRequest::Read {
                account: account.clone(),
            },
            now,
        ) else {
            return Err(TestCaseError::fail("read after enrol must succeed"));
        };
        prop_assert_eq!(read_after, LoginResponse::CurrentBinding(Some(stored)));

        // Second enrolment over an already-bound account is refused (#5885 invariant 2).
        let session_b = AuthenticatedAccount::from_verified_login(account.clone());
        let Ok(signed_b) = SignedBinding::enrol(
            make_statement(&account, &key_b, recovery, 1),
            &key_b,
        ) else {
            return Err(TestCaseError::fail("second enrolment signing must succeed"));
        };
        let dup_res = auth.dispatch(
            LoginRequest::Enrol {
                session: session_b,
                signed: signed_b,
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
    }

    #[test]
    fn unconfigured_opaque_oidc_and_unknown_sessions_fail_closed(
        acct_name in "[a-z][a-z0-9_-]{1,12}",
        token in "[a-zA-Z0-9_-]{1,24}",
        payload in prop::collection::vec(any::<u8>(), 0..=16),
        key_bytes in any::<[u8; 32]>(),
        now in 1_000_000u64..=2_000_000_000u64,
    ) {
        let (_dir, auth) = make_authorizer("id-login", 300)?;
        let Ok(account) = AuthAccount::opaque(&acct_name) else {
            return Err(TestCaseError::fail("valid account name should parse"));
        };

        prop_assert!(auth.dispatch(
            LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request: payload.clone(),
            },
            now,
        ).is_err(), "assertion failed");
        prop_assert!(auth.dispatch(
            LoginRequest::OpaqueLoginStart {
                account: account.clone(),
                request: payload.clone(),
            },
            now,
        ).is_err(), "assertion failed");
        prop_assert!(auth.dispatch(
            LoginRequest::OpaqueLoginFinish {
                handle: token.clone(),
                finalization: payload,
            },
            now,
        ).is_err(), "assertion failed");
        prop_assert!(auth.dispatch(LoginRequest::OidcLoginStart, now).is_err());
        prop_assert!(auth.dispatch(
            LoginRequest::OidcLoginFinish {
                state: token.clone(),
                code: String::from("code"),
            },
            now,
        ).is_err(), "assertion failed");

        let key = SigningKey::from_bytes(&key_bytes);
        let Ok(signed) = SignedBinding::enrol(
            make_statement(&account, &key, [7; 32], 1),
            &key,
        ) else {
            return Err(TestCaseError::fail("enrolment signing must succeed"));
        };
        prop_assert!(auth.dispatch(
            LoginRequest::EnrolWithSession {
                session: token,
                signed,
            },
            now,
        ).is_err(), "assertion failed");

        let Ok(read_after) = auth.dispatch(LoginRequest::Read { account }, now) else {
            return Err(TestCaseError::fail("read must succeed"));
        };
        prop_assert_eq!(read_after, LoginResponse::CurrentBinding(None));
    }

    #[test]
    fn bound_account_challenge_issuance_respects_purpose_and_ttl(
        acct_name in "[a-z][a-z0-9_-]{1,12}",
        key_bytes in any::<[u8; 32]>(),
        purpose in purpose_strategy(),
        ttl_secs in 1u64..=3600u64,
        now in 1_000_000u64..=2_000_000_000u64,
    ) {
        let (_dir, auth) = make_authorizer("id-login", ttl_secs)?;
        let Ok(account) = AuthAccount::opaque(&acct_name) else {
            return Err(TestCaseError::fail("valid account name should parse"));
        };
        let key = SigningKey::from_bytes(&key_bytes);
        let session = AuthenticatedAccount::from_verified_login(account.clone());
        let Ok(signed) = SignedBinding::enrol(
            make_statement(&account, &key, [1; 32], 1),
            &key,
        ) else {
            return Err(TestCaseError::fail("enrolment signing must succeed"));
        };
        let Ok(_) = auth.dispatch(LoginRequest::Enrol { session, signed }, now) else {
            return Err(TestCaseError::fail("enrolment must succeed"));
        };

        let Ok(resp) = auth.dispatch(
            LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: purpose.clone(),
            },
            now,
        ) else {
            return Err(TestCaseError::fail("challenge issuance for bound account must succeed"));
        };
        let LoginResponse::Challenge(challenge) = resp else {
            return Err(TestCaseError::fail("expected LoginResponse::Challenge"));
        };
        prop_assert_eq!(challenge.account, account);
        prop_assert_eq!(challenge.purpose, purpose);
        prop_assert_eq!(challenge.expires_at, now.saturating_add(ttl_secs));
    }
}
