//! Phase 16 Part 2 cross-module property-based integration tests for
//! `login_wire`, `login_client`, `login_authorizer`, `oidc_http`, and
//! `oidc_relying_party` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use std::sync::Arc;

use id_core::oidc_login::IdTokenPolicy;
use id_store::LoginHttpClient;
use id_store::login_authorizer::{
    LoginAuthorizer, LoginRequest, LoginRoute, MAX_LOGIN_SESSIONS, MAX_PENDING_LOGINS,
    MAX_PENDING_OIDC_LOGINS,
};
use id_store::login_binding::LoginBindingStore;
use id_store::login_wire::{MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, encode_request};
use id_store::oidc_http::{
    CONNECT_TIMEOUT, JWKS_CACHE_TTL, MAX_DOCUMENT_BYTES, ProviderEndpoints, REQUEST_TIMEOUT,
    discovery_url,
};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig};
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

fn ascii_text(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0x21u8..=0x7eu8, min..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn host_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,12}\\.[a-z]{2,6}".prop_map(String::from)
}

fn path_strategy() -> impl Strategy<Value = String> {
    "/[a-z0-9/_-]{0,24}".prop_map(String::from)
}

fn client_id_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,32}".prop_map(String::from)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_login_wire_roundtrip_and_text_body_bounds(
        state in ascii_text(1, 200),
        code in ascii_text(1, 200),
        handle in ascii_text(1, 128),
        finalization in proptest::collection::vec(any::<u8>(), 0..=256),
        extra_text in 1usize..=64usize,
        extra_body in 1usize..=128usize,
    ) {
        let oidc_req = LoginRequest::OidcLoginFinish {
            state: state.clone(),
            code: code.clone(),
        };
        let (route, body) = encode_request(&oidc_req).unwrap();
        prop_assert_eq!(route, LoginRoute::OidcLoginFinish);
        prop_assert_eq!(route.method(), "POST");
        prop_assert_eq!(route.path(), "/login/oidc/finish");
        prop_assert!(body.len() <= MAX_BODY_BYTES);
        match decode_request(route, &body).unwrap() {
            LoginRequest::OidcLoginFinish {
                state: dec_state,
                code: dec_code,
            } => {
                prop_assert_eq!(dec_state, state);
                prop_assert_eq!(dec_code, code);
            }
            other => prop_assert!(false, "unexpected decoded request: {:?}", other),
        }

        let opaque_req = LoginRequest::OpaqueLoginFinish {
            handle: handle.clone(),
            finalization: finalization.clone(),
        };
        let (o_route, o_body) = encode_request(&opaque_req).unwrap();
        prop_assert_eq!(o_route, LoginRoute::OpaqueLoginFinish);
        prop_assert_eq!(o_route.method(), "POST");
        prop_assert_eq!(o_route.path(), "/login/opaque/login/finish");
        prop_assert!(o_body.len() <= MAX_BODY_BYTES);
        match decode_request(o_route, &o_body).unwrap() {
            LoginRequest::OpaqueLoginFinish {
                handle: dec_handle,
                finalization: dec_fin,
            } => {
                prop_assert_eq!(dec_handle, handle);
                prop_assert_eq!(dec_fin, finalization);
            }
            other => prop_assert!(false, "unexpected decoded request: {:?}", other),
        }

        let oversized_body = vec![0xA0u8; MAX_BODY_BYTES + extra_body];
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &oversized_body).is_err());

        let too_long_req = LoginRequest::OidcLoginFinish {
            state: "s".repeat(MAX_TEXT_BYTES + extra_text),
            code: "ok".to_owned(),
        };
        if let Ok((r, b)) = encode_request(&too_long_req) {
            prop_assert!(decode_request(r, &b).is_err());
        }
    }

    #[test]
    fn prop_login_http_client_and_oidc_provider_endpoints_fail_closed(
        host in host_strategy(),
        slashes in 0usize..=4usize,
        port in 1024u16..=65000u16,
    ) {
        let suffix = "/".repeat(slashes);
        let https_url = format!("https://{host}{suffix}");
        let client = LoginHttpClient::new(&https_url).unwrap();
        prop_assert_eq!(client.base_url(), format!("https://{host}"));

        let lb_url = format!("http://127.0.0.1:{port}{suffix}");
        let lb_client = LoginHttpClient::new(&lb_url).unwrap();
        prop_assert_eq!(lb_client.base_url(), format!("http://127.0.0.1:{port}"));

        prop_assert!(LoginHttpClient::new(&format!("http://{host}")).is_err());
        prop_assert!(LoginHttpClient::new(&format!("https://{host}?q=1")).is_err());
        prop_assert!(LoginHttpClient::new(&format!("https://{host}#frag")).is_err());

        let issuer = format!("https://{host}");
        prop_assert_eq!(
            discovery_url(&format!("{issuer}{suffix}")),
            format!("{issuer}/.well-known/openid-configuration")
        );

        let valid_doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": format!("https://{host}/authorize"),
            "token_endpoint": format!("https://{host}/token"),
            "jwks_uri": format!("https://{host}/jwks.json"),
        })
        .to_string();
        let parsed = ProviderEndpoints::parse(&valid_doc, &issuer).unwrap();
        prop_assert_eq!(parsed.issuer, issuer.clone());
        prop_assert_eq!(parsed.token_endpoint, format!("https://{host}/token"));
        prop_assert!(ProviderEndpoints::parse(&valid_doc, "https://mismatch.invalid").is_err());
    }

    #[test]
    fn prop_oidc_relying_party_config_validation_boundaries(
        host in host_strategy(),
        auth_path in path_strategy(),
        cb_path in path_strategy(),
        client_id in client_id_strategy(),
        leeway_secs in 0u64..=3600u64,
        loopback in prop_oneof![Just("localhost"), Just("127.0.0.1"), Just("[::1]")],
        port in 1024u16..=65535u16,
    ) {
        let https_cfg = OidcConfig {
            authorization_endpoint: format!("https://{host}{auth_path}"),
            redirect_uri: format!("https://{host}{cb_path}"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id: client_id.clone(),
                leeway_secs,
            },
        };
        prop_assert!(https_cfg.validate().is_ok());

        let loopback_cfg = OidcConfig {
            authorization_endpoint: format!("http://{loopback}:{port}/authorize"),
            redirect_uri: format!("http://{loopback}:{port}{cb_path}"),
            policy: IdTokenPolicy {
                issuer: format!("http://{loopback}:{port}"),
                client_id: client_id.clone(),
                leeway_secs,
            },
        };
        prop_assert!(loopback_cfg.validate().is_ok());

        let insecure_cfg = OidcConfig {
            authorization_endpoint: format!("http://{host}{auth_path}"),
            redirect_uri: format!("https://{host}{cb_path}"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id: client_id.clone(),
                leeway_secs,
            },
        };
        prop_assert!(insecure_cfg.validate().is_err());

        let empty_client_cfg = OidcConfig {
            authorization_endpoint: format!("https://{host}{auth_path}"),
            redirect_uri: format!("https://{host}{cb_path}"),
            policy: IdTokenPolicy {
                issuer: format!("https://{host}"),
                client_id: String::new(),
                leeway_secs,
            },
        };
        prop_assert!(empty_client_cfg.validate().is_err());
    }
}

#[test]
fn login_authorizer_limits_and_oidc_http_constants_hold() {
    assert_eq!(MAX_PENDING_LOGINS, 1024);
    assert_eq!(MAX_LOGIN_SESSIONS, 1024);
    assert_eq!(MAX_PENDING_OIDC_LOGINS, 1024);
    assert_eq!(MAX_DOCUMENT_BYTES, 64 * 1024);
    assert!(MAX_TOKEN_RESPONSE_BYTES > 0);
    assert!(JWKS_CACHE_TTL.as_secs() > 0);
    assert!(CONNECT_TIMEOUT.as_secs() > 0);
    assert!(REQUEST_TIMEOUT >= CONNECT_TIMEOUT);

    let dir = tempdir().unwrap();
    let db = Arc::new(Database::create(dir.path().join("login_auth.redb")).unwrap());
    let bindings = LoginBindingStore::new(Arc::clone(&db)).unwrap();
    let _authorizer = LoginAuthorizer::new(bindings);
}
