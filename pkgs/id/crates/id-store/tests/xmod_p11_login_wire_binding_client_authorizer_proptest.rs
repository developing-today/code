//! Cross-module property-based tests for `login_wire`, `login_binding`,
//! `login_client`, and `login_authorizer` (Phase 11 Part 1, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use id_core::login_binding::{AuthAccount, AuthMethod};
use id_store::login_authorizer::{LoginAuthorizer, LoginRequest, LoginResponse, LoginRoute};
use id_store::login_binding::LoginBindingStore;
use id_store::login_client::LoginHttpClient;
use id_store::login_wire::{
    MAX_BODY_BYTES, decode_request, decode_response, encode_request, encode_response,
};
use proptest::prelude::*;
use redb::Database;

proptest! {
    #[test]
    fn login_wire_read_request_and_empty_binding_response_roundtrip(
        subject in "[a-zA-Z0-9_-]{1,48}",
    ) {
        let account = AuthAccount {
            method: AuthMethod::Opaque,
            subject,
        };
        let req = LoginRequest::Read {
            account: account.clone(),
        };
        let (route, encoded) = encode_request(&req).unwrap();
        prop_assert_eq!(route, LoginRoute::ReadBinding);
        prop_assert!(encoded.len() <= MAX_BODY_BYTES);
        let decoded = decode_request(route, &encoded).unwrap();
        match decoded {
            LoginRequest::Read { account: out } => prop_assert_eq!(out, account),
            other => prop_assert!(false, "unexpected decoded variant: {:?}", other),
        }

        let resp = LoginResponse::CurrentBinding(None);
        let resp_bytes = encode_response(&resp).unwrap();
        let decoded_resp = decode_response(LoginRoute::ReadBinding, &resp_bytes).unwrap();
        prop_assert_eq!(decoded_resp, resp);
    }

    #[test]
    fn login_wire_rejects_oversized_bodies(
        extra in 1usize..64,
    ) {
        let huge = vec![0u8; MAX_BODY_BYTES + extra];
        prop_assert!(decode_request(LoginRoute::ReadBinding, &huge).is_err());
        prop_assert!(decode_response(LoginRoute::ReadBinding, &huge).is_err());
    }

    #[test]
    fn login_authorizer_read_on_empty_in_memory_store_returns_none(
        subject in "[a-zA-Z0-9_-]{1,32}",
        now in 1u64..10_000_000,
    ) {
        let db = Arc::new(
            Database::builder()
                .create_with_backend(redb::backends::InMemoryBackend::new())
                .unwrap(),
        );
        let store = LoginBindingStore::new(db).unwrap();
        let auth = LoginAuthorizer::new(store, "https://example.test", 300).unwrap();
        let req = LoginRequest::Read {
            account: AuthAccount {
                method: AuthMethod::Opaque,
                subject,
            },
        };
        let resp = auth.dispatch(req, now).unwrap();
        prop_assert_eq!(resp, LoginResponse::CurrentBinding(None));
    }

    #[test]
    fn login_http_client_validates_base_url_scheme(
        host in "[a-z0-9-]{1,24}",
    ) {
        let valid_url = format!("https://{host}.example.test");
        let client = LoginHttpClient::new(&valid_url).unwrap();
        prop_assert_eq!(client.base_url(), valid_url.as_str());
        prop_assert!(LoginHttpClient::new("").is_err());
    }
}
