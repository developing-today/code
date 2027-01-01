//! Pass-5 Batch 23 (`005026`) property-based tests for `id_store::login_wire` (`Refs #5885`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::login_binding::{AuthAccount, ChallengePurpose};
use id_store::login_authorizer::{LoginRequest, LoginResponse, LoginRoute};
use id_store::login_wire::{
    CONTENT_TYPE, MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, decode_response, encode_request,
    encode_response,
};
use proptest::prelude::*;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn arb_purpose() -> impl Strategy<Value = ChallengePurpose> {
    // The real variants (login_binding.rs:807-821); DeviceEnrolment needs a
    // valid device key and a non-empty scope to survive `from_wire`'s check.
    prop_oneof![
        Just(ChallengePurpose::LoginAcceptance),
        Just(ChallengePurpose::PasswordReplacement),
        Just(ChallengePurpose::DeviceEnrolment {
            device_key: SigningKey::from_bytes(&[3; 32]).verifying_key().to_bytes(),
            scope: vec!["world-a:read".to_owned()],
        }),
    ]
}

proptest! {
    #![proptest_config(proptest_cfg(64))]

    #[test]
    fn prop_encode_decode_request_roundtrip_across_wire_routes(
        username in "[a-z0-9_-]{1,24}",
        purpose in arb_purpose(),
        opaque_req in proptest::collection::vec(any::<u8>(), 0..=128),
        handle in "[a-zA-Z0-9._-]{1,64}",
        finalization in proptest::collection::vec(any::<u8>(), 0..=128),
        state in "[a-zA-Z0-9._-]{1,64}",
        code in "[a-zA-Z0-9._-]{1,64}",
    ) {
        prop_assert_eq!(CONTENT_TYPE, "application/cbor");
        prop_assert_eq!(MAX_BODY_BYTES, 64 * 1024);
        prop_assert_eq!(MAX_TEXT_BYTES, 4096);

        let account = match AuthAccount::opaque(&username) {
            Ok(a) => a,
            Err(err) => return Err(TestCaseError::fail(format!("opaque account failed: {err}"))),
        };

        let requests = vec![
            LoginRequest::Read { account: account.clone() },
            LoginRequest::IssueChallenge { account: account.clone(), purpose },
            LoginRequest::OpaqueRegistrationStart { account: account.clone(), request: opaque_req.clone() },
            LoginRequest::OpaqueLoginStart { account, request: opaque_req },
            LoginRequest::OpaqueLoginFinish { handle, finalization },
            LoginRequest::OidcLoginStart,
            LoginRequest::OidcLoginFinish { state, code },
        ];

        for req in requests {
            let (route, body) = match encode_request(&req) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("encode_request failed: {err}"))),
            };
            let decoded = match decode_request(route, &body) {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("decode_request failed: {err}"))),
            };
            // LoginRequest has no PartialEq (login_authorizer.rs:183-184);
            // its encoding is canonical, so equal bytes are equal requests
            // (same oracle as login_wire.rs:700-702).
            let reencoded = match encode_request(&decoded) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("re-encode failed: {err}"))),
            };
            prop_assert_eq!(reencoded, (route, body));
        }
    }

    #[test]
    fn prop_encode_decode_response_roundtrip_across_wire_routes(
        resp_bytes in proptest::collection::vec(any::<u8>(), 0..=128),
        handle in "[a-zA-Z0-9._-]{1,64}",
        session in "[a-zA-Z0-9._-]{1,64}",
        wrapped in proptest::collection::vec(any::<u8>(), 0..=128),
        auth_url in "https://[a-z]{3,10}\\.example/[a-z]{1,12}",
        state in "[a-zA-Z0-9._-]{1,64}",
    ) {
        let cases = vec![
            (LoginRoute::ReadBinding, LoginResponse::CurrentBinding(None)),
            (LoginRoute::OpaqueRegistrationFinish, LoginResponse::OpaqueRegistered),
            (
                LoginRoute::OpaqueRegistrationStart,
                LoginResponse::OpaqueRegistrationResponse(resp_bytes.clone()),
            ),
            (
                LoginRoute::OpaqueLoginStart,
                LoginResponse::OpaqueLoginStarted {
                    handle,
                    response: resp_bytes,
                },
            ),
            (
                LoginRoute::OpaqueLoginFinish,
                LoginResponse::OpaqueLoggedIn {
                    session,
                    wrapped_id_key: wrapped,
                },
            ),
            (
                LoginRoute::OidcLoginStart,
                LoginResponse::OidcLoginStarted {
                    authorization_url: auth_url,
                    state,
                },
            ),
        ];

        for (route, response) in cases {
            let encoded = match encode_response(&response) {
                Ok(b) => b,
                Err(err) => return Err(TestCaseError::fail(format!("encode_response failed: {err}"))),
            };
            let decoded = match decode_response(route, &encoded) {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("decode_response failed: {err}"))),
            };
            prop_assert_eq!(decoded, response);
        }
    }

    #[test]
    fn prop_enrol_route_refused_and_oversized_or_unknown_fields_rejected(
        extra_key in "[a-z_]{1,16}".prop_filter("not a known oidc_start field", |k| !k.is_empty()),
        extra_text_len in (MAX_TEXT_BYTES + 1)..=(MAX_TEXT_BYTES + 64),
    ) {
        // POST /login/bindings has no wire form even for an empty canonical CBOR map.
        let empty_map = match encode_canonical(&Value::Map(Vec::new())) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode empty map failed: {err}"))),
        };
        prop_assert!(decode_request(LoginRoute::EnrolBinding, &empty_map).is_err());

        // Unknown field on OidcLoginStart (which expects an empty map) is rejected.
        let map_with_unknown = Value::Map(vec![(
            Value::Text(extra_key),
            Value::Text("unexpected".to_owned()),
        )]);
        let unknown_bytes = match encode_canonical(&map_with_unknown) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("encode unknown map failed: {err}"))),
        };
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &unknown_bytes).is_err());

        // Oversized body (> MAX_BODY_BYTES) is rejected before decoding.
        let oversized = vec![0xa0u8; MAX_BODY_BYTES + 1];
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &oversized).is_err());
        prop_assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &oversized).is_err());

        // Oversized text field (> MAX_TEXT_BYTES) is rejected on OidcLoginFinish.
        let big_state = "s".repeat(extra_text_len);
        let req = LoginRequest::OidcLoginFinish {
            state: big_state,
            code: "ok".to_owned(),
        };
        if let Ok((route, body)) = encode_request(&req) {
            prop_assert!(decode_request(route, &body).is_err());
        }
    }
}
