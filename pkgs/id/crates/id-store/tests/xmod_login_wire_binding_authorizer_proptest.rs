//! Cross-module property-based integration tests spanning `login_wire`,
//! `login_binding`, and `login_authorizer` (`Refs #4405`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, BindingStatement, CustodyProfile, SignedBinding,
};
use id_store::login_authorizer::{
    LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute, MAX_LOGIN_SESSIONS,
    MAX_PENDING_LOGINS, MAX_PENDING_OIDC_LOGINS,
};
use id_store::login_binding::LoginBindingStore;
use id_store::login_wire::{
    CONTENT_TYPE, MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, decode_response, encode_request,
    encode_response, serve,
};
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

fn arb_route() -> impl Strategy<Value = LoginRoute> {
    prop::sample::select(ALL_ROUTES.to_vec())
}

fn arb_account_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,31}"
}

fn arb_token() -> impl Strategy<Value = String> {
    "[A-Za-z0-9._-]{1,64}"
}

fn make_signed_binding(account: &AuthAccount, seed: [u8; 32], recovery: [u8; 32]) -> SignedBinding {
    let key = SigningKey::from_bytes(&seed);
    let statement = BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: recovery,
        generation: 1,
        prev: None,
    };
    SignedBinding::enrol(statement, &key).unwrap()
}

#[test]
fn login_routes_have_unique_method_path_pairs_and_valid_constants() {
    assert_eq!(CONTENT_TYPE, "application/cbor");
    assert_eq!(MAX_BODY_BYTES, 64 * 1024);
    assert_eq!(MAX_TEXT_BYTES, 4096);
    assert!(MAX_PENDING_LOGINS > 0);
    assert!(MAX_LOGIN_SESSIONS > 0);
    assert!(MAX_PENDING_OIDC_LOGINS > 0);

    let mut pairs = HashSet::new();
    for route in ALL_ROUTES {
        let method = route.method();
        let path = route.path();
        assert!(matches!(method, "GET" | "POST" | "PUT"));
        assert!(path.starts_with("/login/"));
        assert!(
            pairs.insert((method, path)),
            "duplicate (method, path) for {route:?}: ({method}, {path})"
        );
    }
    assert_eq!(pairs.len(), ALL_ROUTES.len());
}

proptest! {
    #[test]
    fn prop_read_request_wire_roundtrip_and_route_agreement(name in arb_account_name()) {
        let account = AuthAccount::opaque(&name).unwrap();
        let req = LoginRequest::Read { account: account.clone() };
        prop_assert_eq!(LoginAuthorizer::route_of(&req), LoginRoute::ReadBinding);

        let (route, body) = encode_request(&req).unwrap();
        prop_assert_eq!(route, LoginRoute::ReadBinding);
        prop_assert!(body.len() <= MAX_BODY_BYTES);

        let decoded = decode_request(route, &body).unwrap();
        prop_assert_eq!(LoginAuthorizer::route_of(&decoded), LoginRoute::ReadBinding);
        match decoded {
            LoginRequest::Read { account: decoded_account } => {
                prop_assert_eq!(decoded_account, account);
            }
            other => prop_assert!(false, "expected Read, got {other:?}"),
        }
    }

    #[test]
    fn prop_opaque_start_and_finish_requests_roundtrip(
        name in arb_account_name(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        handle in arb_token(),
        finalization in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let account = AuthAccount::opaque(&name).unwrap();

        let reg_req = LoginRequest::OpaqueRegistrationStart {
            account: account.clone(),
            request: payload.clone(),
        };
        let (route, body) = encode_request(&reg_req).unwrap();
        prop_assert_eq!(route, LoginRoute::OpaqueRegistrationStart);
        match decode_request(route, &body).unwrap() {
            LoginRequest::OpaqueRegistrationStart { account: a, request: r } => {
                prop_assert_eq!(a, account.clone());
                prop_assert_eq!(r, payload.clone());
            }
            other => prop_assert!(false, "unexpected variant {other:?}"),
        }

        let login_start = LoginRequest::OpaqueLoginStart {
            account: account.clone(),
            request: payload.clone(),
        };
        let (route, body) = encode_request(&login_start).unwrap();
        prop_assert_eq!(route, LoginRoute::OpaqueLoginStart);
        match decode_request(route, &body).unwrap() {
            LoginRequest::OpaqueLoginStart { account: a, request: r } => {
                prop_assert_eq!(a, account);
                prop_assert_eq!(r, payload);
            }
            other => prop_assert!(false, "unexpected variant {other:?}"),
        }

        let login_finish = LoginRequest::OpaqueLoginFinish {
            handle: handle.clone(),
            finalization: finalization.clone(),
        };
        let (route, body) = encode_request(&login_finish).unwrap();
        prop_assert_eq!(route, LoginRoute::OpaqueLoginFinish);
        match decode_request(route, &body).unwrap() {
            LoginRequest::OpaqueLoginFinish { handle: h, finalization: f } => {
                prop_assert_eq!(h, handle);
                prop_assert_eq!(f, finalization);
            }
            other => prop_assert!(false, "unexpected variant {other:?}"),
        }
    }

    #[test]
    fn prop_oidc_and_enrol_with_session_requests_roundtrip(
        state in arb_token(),
        code in arb_token(),
        session in arb_token(),
        name in arb_account_name(),
        seed in any::<[u8; 32]>(),
        recovery in any::<[u8; 32]>(),
    ) {
        let (route, body) = encode_request(&LoginRequest::OidcLoginStart).unwrap();
        prop_assert_eq!(route, LoginRoute::OidcLoginStart);
        prop_assert!(matches!(decode_request(route, &body).unwrap(), LoginRequest::OidcLoginStart));

        let finish = LoginRequest::OidcLoginFinish {
            state: state.clone(),
            code: code.clone(),
        };
        let (route, body) = encode_request(&finish).unwrap();
        prop_assert_eq!(route, LoginRoute::OidcLoginFinish);
        match decode_request(route, &body).unwrap() {
            LoginRequest::OidcLoginFinish { state: s, code: c } => {
                prop_assert_eq!(s, state);
                prop_assert_eq!(c, code);
            }
            other => prop_assert!(false, "unexpected variant {other:?}"),
        }

        let account = AuthAccount::opaque(&name).unwrap();
        let signed = make_signed_binding(&account, seed, recovery);
        let enrol = LoginRequest::EnrolWithSession {
            session: session.clone(),
            signed: signed.clone(),
        };
        let (route, body) = encode_request(&enrol).unwrap();
        prop_assert_eq!(route, LoginRoute::EnrolWithSession);
        match decode_request(route, &body).unwrap() {
            LoginRequest::EnrolWithSession { session: s, signed: sb } => {
                prop_assert_eq!(s, session);
                prop_assert_eq!(sb, signed);
            }
            other => prop_assert!(false, "unexpected variant {other:?}"),
        }
    }

    #[test]
    fn prop_response_roundtrips_for_stateless_variants(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
        handle in arb_token(),
        session in arb_token(),
        url_slug in arb_token(),
        state in arb_token(),
        name in arb_account_name(),
    ) {
        let resp_none = LoginResponse::CurrentBinding(None);
        let enc = encode_response(&resp_none).unwrap();
        prop_assert_eq!(decode_response(LoginRoute::ReadBinding, &enc).unwrap(), resp_none);

        let reg_resp = LoginResponse::OpaqueRegistrationResponse(bytes.clone());
        let enc = encode_response(&reg_resp).unwrap();
        prop_assert_eq!(
            decode_response(LoginRoute::OpaqueRegistrationStart, &enc).unwrap(),
            reg_resp
        );

        let reg_done = LoginResponse::OpaqueRegistered;
        let enc = encode_response(&reg_done).unwrap();
        prop_assert_eq!(
            decode_response(LoginRoute::OpaqueRegistrationFinish, &enc).unwrap(),
            reg_done
        );

        let started = LoginResponse::OpaqueLoginStarted {
            handle,
            response: bytes.clone(),
        };
        let enc = encode_response(&started).unwrap();
        prop_assert_eq!(
            decode_response(LoginRoute::OpaqueLoginStart, &enc).unwrap(),
            started
        );

        let logged_in = LoginResponse::OpaqueLoggedIn {
            session: session.clone(),
            wrapped_id_key: bytes,
        };
        let enc = encode_response(&logged_in).unwrap();
        prop_assert_eq!(
            decode_response(LoginRoute::OpaqueLoginFinish, &enc).unwrap(),
            logged_in
        );

        let oidc_started = LoginResponse::OidcLoginStarted {
            authorization_url: format!("https://idp.example/auth?x={url_slug}"),
            state,
        };
        let enc = encode_response(&oidc_started).unwrap();
        prop_assert_eq!(
            decode_response(LoginRoute::OidcLoginStart, &enc).unwrap(),
            oidc_started
        );

        let oidc_logged_in = LoginResponse::OidcLoggedIn {
            session,
            account: AuthAccount::opaque(&name).unwrap(),
        };
        let enc = encode_response(&oidc_logged_in).unwrap();
        prop_assert_eq!(
            decode_response(LoginRoute::OidcLoginFinish, &enc).unwrap(),
            oidc_logged_in
        );
    }

    #[test]
    fn prop_oversize_body_is_rejected_for_every_route(
        route in arb_route(),
        extra in 1usize..=64usize,
    ) {
        let oversized = vec![0xa0u8; MAX_BODY_BYTES + extra];
        prop_assert!(decode_request(route, &oversized).is_err());
        prop_assert!(decode_response(route, &oversized).is_err());
    }

    #[test]
    fn prop_oversize_text_field_is_rejected_on_decode(
        extra in 1usize..=32usize,
        code in arb_token(),
    ) {
        let too_long_state = "a".repeat(MAX_TEXT_BYTES + extra);
        let req = LoginRequest::OidcLoginFinish {
            state: too_long_state,
            code,
        };
        if let Ok((route, body)) = encode_request(&req) {
            prop_assert!(decode_request(route, &body).is_err());
        }
    }

    #[test]
    fn prop_serve_read_unbound_account_returns_none_through_redb(
        name in arb_account_name(),
        now in 1_000_000u64..2_000_000_000u64,
    ) {
        let dir = tempdir().unwrap();
        let db = Arc::new(Database::create(dir.path().join("login.redb")).unwrap());
        let store = LoginBindingStore::new(db).unwrap();
        let authorizer = LoginAuthorizer::new(store, "id-login", 300).unwrap();

        let account = AuthAccount::opaque(&name).unwrap();
        let (route, body) = encode_request(&LoginRequest::Read { account }).unwrap();
        let raw_resp = serve(&authorizer, route, &body, now).unwrap();
        let decoded = decode_response(route, &raw_resp).unwrap();
        prop_assert_eq!(decoded, LoginResponse::CurrentBinding(None));
    }
}
