#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for [`id_store::login_wire`]:
//! canonical CBOR request/response round-trips, `MAX_BODY_BYTES` and
//! `MAX_TEXT_BYTES` enforcement, unknown-field rejection, and refusal of
//! `LoginRoute::EnrolBinding` on the wire.
//!
//! Producer batch `154359` (Refs #5885, #13710, #4405, #20785).

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::login_binding::{AuthAccount, ChallengePurpose};
use id_core::opaque_login::ClientUpload;
use id_store::login_authorizer::{LoginRequest, LoginResponse, LoginRoute};
use id_store::login_wire::{
    CONTENT_TYPE, MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, decode_response, encode_request,
    encode_response,
};
use proptest::prelude::*;

fn ascii_ident(min_len: usize, max_len: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', min_len..=max_len)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn opaque_and_oidc_requests_round_trip_canonically(
        user in ascii_ident(1, 24),
        handle in ascii_ident(1, 64),
        state in ascii_ident(1, 64),
        code in ascii_ident(1, 64),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        wrapped in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assert_eq!(CONTENT_TYPE, "application/cbor");
        let account = AuthAccount::opaque(&user).unwrap();

        let requests = vec![
            LoginRequest::Read { account: account.clone() },
            LoginRequest::IssueChallenge {
                account: account.clone(),
                // `ChallengePurpose::check` (id-core login_binding.rs)
                // requires a device_key that is a valid Ed25519
                // verifying key — the raw bytes [7u8; 32] are not —
                // and a non-empty scope. Production's own tests use a
                // signing key's verifying key and a named scope.
                purpose: ChallengePurpose::DeviceEnrolment {
                    device_key: SigningKey::from_bytes(&[7u8; 32])
                        .verifying_key()
                        .to_bytes(),
                    scope: vec!["world-a:read".to_owned()],
                },
            },
            LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request: payload.clone(),
            },
            LoginRequest::OpaqueRegistrationFinish {
                account: account.clone(),
                upload: ClientUpload {
                    registration: payload.clone(),
                    wrapped_id_key: wrapped,
                },
                authority: None,
            },
            LoginRequest::OpaqueLoginStart {
                account,
                request: payload.clone(),
            },
            LoginRequest::OpaqueLoginFinish {
                handle,
                finalization: payload,
            },
            LoginRequest::OidcLoginStart,
            LoginRequest::OidcLoginFinish { state, code },
        ];

        for req in &requests {
            let (route, encoded) = encode_request(req).unwrap();
            prop_assert!(encoded.len() <= MAX_BODY_BYTES);
            let decoded = decode_request(route, &encoded).unwrap();
            let (route2, reencoded) = encode_request(&decoded).unwrap();
            prop_assert_eq!(route, route2);
            prop_assert_eq!(encoded, reencoded);
        }
    }

    #[test]
    fn responses_round_trip_canonically_across_routes(
        user in ascii_ident(1, 24),
        handle in ascii_ident(1, 64),
        session in ascii_ident(1, 64),
        state in ascii_ident(1, 64),
        url_suffix in ascii_ident(1, 64),
        bytes in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let account = AuthAccount::opaque(&user).unwrap();
        let cases = vec![
            (LoginRoute::ReadBinding, LoginResponse::CurrentBinding(None)),
            (
                LoginRoute::OpaqueRegistrationStart,
                LoginResponse::OpaqueRegistrationResponse(bytes.clone()),
            ),
            (
                LoginRoute::OpaqueRegistrationFinish,
                LoginResponse::OpaqueRegistered,
            ),
            (
                LoginRoute::OpaqueLoginStart,
                LoginResponse::OpaqueLoginStarted {
                    handle,
                    response: bytes.clone(),
                },
            ),
            (
                LoginRoute::OpaqueLoginFinish,
                LoginResponse::OpaqueLoggedIn {
                    session: session.clone(),
                    wrapped_id_key: bytes,
                },
            ),
            (
                LoginRoute::OidcLoginStart,
                LoginResponse::OidcLoginStarted {
                    authorization_url: format!("https://idp.example/{url_suffix}"),
                    state,
                },
            ),
            (
                LoginRoute::OidcLoginFinish,
                LoginResponse::OidcLoggedIn { session, account },
            ),
        ];

        for (route, resp) in &cases {
            let encoded = encode_response(resp).unwrap();
            prop_assert!(encoded.len() <= MAX_BODY_BYTES);
            let decoded = decode_response(*route, &encoded).unwrap();
            let reencoded = encode_response(&decoded).unwrap();
            prop_assert_eq!(encoded, reencoded);
        }
    }

    #[test]
    fn oversize_bodies_and_oversize_or_empty_text_fields_are_rejected(
        extra in 1_usize..64_usize,
        code in ascii_ident(1, 16),
    ) {
        // 1. Body over MAX_BODY_BYTES is rejected by both request and response decoders.
        let huge = vec![0_u8; MAX_BODY_BYTES + extra];
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &huge).is_err());
        prop_assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &huge).is_err());

        // 2. Empty text field rejected by decode_request.
        let empty_req = LoginRequest::OidcLoginFinish {
            state: String::new(),
            code: code.clone(),
        };
        let (route, encoded_empty) = encode_request(&empty_req).unwrap();
        prop_assert!(decode_request(route, &encoded_empty).is_err());

        // 3. Text field longer than MAX_TEXT_BYTES rejected by decode_request.
        let long_req = LoginRequest::OidcLoginFinish {
            state: "a".repeat(MAX_TEXT_BYTES + 1),
            code,
        };
        let (route, encoded_long) = encode_request(&long_req).unwrap();
        prop_assert!(decode_request(route, &encoded_long).is_err());
    }

    #[test]
    fn enrol_binding_and_unknown_fields_are_always_refused_on_wire(
        unknown_key in ascii_ident(1, 24),
        val in ascii_ident(1, 24),
    ) {
        // Empty map on EnrolBinding must be refused.
        let empty_map = encode_canonical(&Value::Map(Vec::new())).unwrap();
        prop_assert!(decode_request(LoginRoute::EnrolBinding, &empty_map).is_err());

        // Unknown field on OidcLoginStart (which expects empty map) must be refused.
        let extra_map = encode_canonical(&Value::Map(vec![(
            Value::Text(unknown_key),
            Value::Text(val),
        )]))
        .unwrap();
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &extra_map).is_err());
        prop_assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &extra_map).is_err());
    }
}
