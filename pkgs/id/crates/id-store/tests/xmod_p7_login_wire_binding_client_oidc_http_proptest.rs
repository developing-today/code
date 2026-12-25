#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Phase 7 cross-module property-based tests for `login_wire`, `login_binding`,
//! `login_client`, and `oidc_http` (`Refs #4405`).

use std::sync::Arc;

use id_store::LoginHttpClient;
use id_store::login_authorizer::{LoginRequest, LoginRoute};
use id_store::login_binding::LoginBindingStore;
use id_store::login_wire::{MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, encode_request};
use id_store::oidc_http::{ProviderEndpoints, discovery_url};
use proptest::prelude::*;
use redb::Database;
use tempfile::tempdir;

fn ascii_text(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0x21u8..=0x7eu8, min..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn oidc_login_finish_wire_roundtrip_and_route(
        state in ascii_text(1, 256),
        code in ascii_text(1, 256),
    ) {
        let req = LoginRequest::OidcLoginFinish {
            state: state.clone(),
            code: code.clone(),
        };
        let (route, body) = encode_request(&req).unwrap();
        prop_assert_eq!(route, LoginRoute::OidcLoginFinish);
        prop_assert!(body.len() <= MAX_BODY_BYTES);
        let decoded = decode_request(route, &body).unwrap();
        match decoded {
            LoginRequest::OidcLoginFinish {
                state: dec_state,
                code: dec_code,
            } => {
                prop_assert_eq!(dec_state, state);
                prop_assert_eq!(dec_code, code);
            }
            other => prop_assert!(false, "unexpected decoded request: {:?}", other),
        }
    }

    #[test]
    fn opaque_login_finish_wire_roundtrip(
        handle in ascii_text(1, 128),
        finalization in proptest::collection::vec(any::<u8>(), 0..=512),
    ) {
        let req = LoginRequest::OpaqueLoginFinish {
            handle: handle.clone(),
            finalization: finalization.clone(),
        };
        let (route, body) = encode_request(&req).unwrap();
        prop_assert_eq!(route, LoginRoute::OpaqueLoginFinish);
        prop_assert!(body.len() <= MAX_BODY_BYTES);
        let decoded = decode_request(route, &body).unwrap();
        match decoded {
            LoginRequest::OpaqueLoginFinish {
                handle: dec_handle,
                finalization: dec_fin,
            } => {
                prop_assert_eq!(dec_handle, handle);
                prop_assert_eq!(dec_fin, finalization);
            }
            other => prop_assert!(false, "unexpected decoded request: {:?}", other),
        }
    }

    #[test]
    fn wire_decode_rejects_oversize_body_and_enrol_binding_route(
        extra in 1usize..=256,
        payload in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let oversized = vec![0xA0u8; MAX_BODY_BYTES + extra];
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &oversized).is_err());
        prop_assert!(decode_request(LoginRoute::EnrolBinding, &payload).is_err());
    }

    #[test]
    fn oidc_login_finish_rejects_text_beyond_max_text_bytes(
        extra in 1usize..=64,
    ) {
        let long_state = "a".repeat(MAX_TEXT_BYTES + extra);
        let req = LoginRequest::OidcLoginFinish {
            state: long_state,
            code: "ok".to_owned(),
        };
        if let Ok((route, body)) = encode_request(&req) {
            prop_assert!(decode_request(route, &body).is_err());
        }
    }

    #[test]
    fn login_http_client_accepts_https_and_loopback_rejects_insecure_or_query(
        host in "[a-z]{3,12}\\.[a-z]{2,6}",
        slashes in 0usize..=4,
        port in 1024u16..=65000u16,
    ) {
        let suffix = "/".repeat(slashes);
        let https_url = format!("https://{host}{suffix}");
        let client = LoginHttpClient::new(&https_url).unwrap();
        prop_assert_eq!(client.base_url(), format!("https://{host}"));

        let loopback_url = format!("http://127.0.0.1:{port}{suffix}");
        let lb_client = LoginHttpClient::new(&loopback_url).unwrap();
        prop_assert_eq!(lb_client.base_url(), format!("http://127.0.0.1:{port}"));

        let insecure_url = format!("http://{host}");
        prop_assert!(LoginHttpClient::new(&insecure_url).is_err());

        let with_query = format!("https://{host}?x=1");
        prop_assert!(LoginHttpClient::new(&with_query).is_err());

        let with_frag = format!("https://{host}#frag");
        prop_assert!(LoginHttpClient::new(&with_frag).is_err());
    }

    #[test]
    fn oidc_discovery_url_and_provider_endpoints_parse_invariants(
        host in "[a-z]{3,12}\\.[a-z]{2,6}",
        slashes in 0usize..=4,
    ) {
        let issuer = format!("https://{host}");
        let with_slashes = format!("{issuer}{}", "/".repeat(slashes));
        prop_assert_eq!(
            discovery_url(&with_slashes),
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
        prop_assert_eq!(parsed.jwks_uri, format!("https://{host}/jwks.json"));

        // Mismatched issuer must fail closed.
        prop_assert!(ProviderEndpoints::parse(&valid_doc, "https://other.invalid").is_err());

        // Non-HTTPS remote token_endpoint must fail closed.
        let insecure_token_doc = serde_json::json!({
            "issuer": issuer,
            "authorization_endpoint": format!("https://{host}/authorize"),
            "token_endpoint": format!("http://{host}/token"),
            "jwks_uri": format!("https://{host}/jwks.json"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&insecure_token_doc, &issuer).is_err());
    }
}

#[test]
fn login_binding_store_initializes_and_reopens_cleanly() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("login_binding.redb");
    let db = Arc::new(Database::create(&db_path).unwrap());
    let _store = LoginBindingStore::new(Arc::clone(&db)).unwrap();
    drop(_store);
    // Re-attaching to the same database must be idempotent.
    let _reopened = LoginBindingStore::new(db).unwrap();
}
