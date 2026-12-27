//! Property-based tests for `id_store::login_wire` (audit batch 185857).
//!
//! Covers canonical CBOR request/response round-trips, `LoginRoute` mapping,
//! strict rejection of `EnrolBinding`, unknown fields, non-map CBOR values,
//! empty/oversized text fields (`MAX_TEXT_BYTES`), and oversized bodies
//! (`MAX_BODY_BYTES`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::login_binding::{AuthAccount, ChallengePurpose};
use id_core::opaque_login::ClientUpload;
use id_store::login_authorizer::{LoginRequest, LoginResponse, LoginRoute};
use id_store::login_wire::{
    CONTENT_TYPE, MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, decode_response, encode_request,
    encode_response,
};
use proptest::prelude::*;

fn arb_nonempty_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,64}"
}

fn arb_username() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

fn arb_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..256)
}

fn arb_account() -> impl Strategy<Value = AuthAccount> {
    arb_username().prop_map(|name| AuthAccount::opaque(&name).expect("valid opaque account"))
}

fn arb_purpose() -> impl Strategy<Value = ChallengePurpose> {
    prop_oneof![
        Just(ChallengePurpose::LoginAcceptance),
        Just(ChallengePurpose::PasswordReplacement),
        any::<[u8; 32]>().prop_map(|seed| ChallengePurpose::DeviceEnrolment {
            device_key: ed25519_dalek::SigningKey::from_bytes(&seed)
                .verifying_key()
                .to_bytes(),
            scope: vec!["world:read".to_owned()],
        }),
    ]
}

proptest! {
    #[test]
    fn request_roundtrip_is_canonical_and_route_consistent(
        account in arb_account(),
        purpose in arb_purpose(),
        bytes_a in arb_bytes(),
        bytes_b in arb_bytes(),
        text_a in arb_nonempty_text(),
        text_b in arb_nonempty_text(),
        variant in 0u8..8,
    ) {
        let request = match variant {
            0 => LoginRequest::Read { account },
            1 => LoginRequest::IssueChallenge { account, purpose },
            2 => LoginRequest::OpaqueRegistrationStart {
                account,
                request: bytes_a,
            },
            3 => LoginRequest::OpaqueRegistrationFinish {
                account,
                upload: ClientUpload {
                    registration: bytes_a,
                    wrapped_id_key: bytes_b,
                },
                authority: None,
            },
            4 => LoginRequest::OpaqueLoginStart {
                account,
                request: bytes_a,
            },
            5 => LoginRequest::OpaqueLoginFinish {
                handle: text_a,
                finalization: bytes_a,
            },
            6 => LoginRequest::OidcLoginStart,
            _ => LoginRequest::OidcLoginFinish {
                state: text_a,
                code: text_b,
            },
        };

        let (route, encoded) = encode_request(&request).expect("encode_request");
        prop_assert!(encoded.len() <= MAX_BODY_BYTES);
        let decoded = decode_request(route, &encoded).expect("decode_request");
        // `LoginRequest` has no `PartialEq` in the current production API;
        // the derived `Debug` form is the value-equality oracle here, and
        // the re-encode assertions below pin the wire identity.
        prop_assert_eq!(format!("{:?}", decoded), format!("{:?}", request));

        let (route2, encoded2) = encode_request(&decoded).expect("re-encode");
        prop_assert_eq!(route2, route);
        prop_assert_eq!(encoded2, encoded);
    }

    #[test]
    fn response_roundtrip_is_canonical(
        account in arb_account(),
        bytes_a in arb_bytes(),
        text_a in arb_nonempty_text(),
        text_b in arb_nonempty_text(),
        variant in 0u8..7,
    ) {
        let (route, response) = match variant {
            0 => (LoginRoute::ReadBinding, LoginResponse::CurrentBinding(None)),
            1 => (LoginRoute::OpaqueRegistrationFinish, LoginResponse::OpaqueRegistered),
            2 => (
                LoginRoute::OpaqueRegistrationStart,
                LoginResponse::OpaqueRegistrationResponse(bytes_a),
            ),
            3 => (
                LoginRoute::OpaqueLoginStart,
                LoginResponse::OpaqueLoginStarted {
                    handle: text_a,
                    response: bytes_a,
                },
            ),
            4 => (
                LoginRoute::OpaqueLoginFinish,
                LoginResponse::OpaqueLoggedIn {
                    session: text_a,
                    wrapped_id_key: bytes_a,
                },
            ),
            5 => (
                LoginRoute::OidcLoginStart,
                LoginResponse::OidcLoginStarted {
                    authorization_url: text_a,
                    state: text_b,
                },
            ),
            _ => (
                LoginRoute::OidcLoginFinish,
                LoginResponse::OidcLoggedIn {
                    session: text_a,
                    account,
                },
            ),
        };

        let encoded = encode_response(&response).expect("encode_response");
        prop_assert!(encoded.len() <= MAX_BODY_BYTES);
        let decoded = decode_response(route, &encoded).expect("decode_response");
        prop_assert_eq!(&decoded, &response);

        let re_encoded = encode_response(&decoded).expect("re-encode");
        prop_assert_eq!(re_encoded, encoded);
    }

    #[test]
    fn decode_rejects_unknown_fields_and_non_maps(
        extra_key in "[a-z_]{1,16}".prop_filter("unknown field", |k| {
            !matches!(
                k.as_str(),
                "signed" | "account" | "purpose" | "response" | "request"
                | "registration" | "wrapped_id_key" | "authority" | "handle"
                | "finalization" | "state" | "code" | "session" | "binding"
                | "challenge" | "verified" | "authorization_url"
            )
        }),
        n in any::<i64>(),
    ) {
        let unknown_map = Value::Map(vec![(Value::Text(extra_key), Value::Text("x".to_owned()))]);
        let unknown_bytes = encode_canonical(&unknown_map).expect("canonical cbor");
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &unknown_bytes).is_err());
        prop_assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &unknown_bytes).is_err());

        let non_map_value = if n >= 0 {
            Value::UInt(u64::try_from(n).unwrap())
        } else {
            Value::Int(n)
        };
        let non_map = encode_canonical(&non_map_value).expect("canonical int");
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &non_map).is_err());
        prop_assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &non_map).is_err());
    }

    #[test]
    fn decode_rejects_empty_and_overlong_text_fields(
        extra_len in 1usize..256,
        valid in arb_nonempty_text(),
    ) {
        let empty_req = LoginRequest::OidcLoginFinish {
            state: String::new(),
            code: valid.clone(),
        };
        let (route, encoded_empty) = encode_request(&empty_req).expect("encode empty");
        prop_assert!(decode_request(route, &encoded_empty).is_err());

        let long_text = "a".repeat(MAX_TEXT_BYTES + extra_len);
        let long_req = LoginRequest::OidcLoginFinish {
            state: long_text.clone(),
            code: valid.clone(),
        };
        let (route, encoded_long) = encode_request(&long_req).expect("encode long");
        prop_assert!(decode_request(route, &encoded_long).is_err());

        let long_resp = LoginResponse::OidcLoginStarted {
            authorization_url: long_text,
            state: valid,
        };
        let encoded_resp = encode_response(&long_resp).expect("encode long resp");
        prop_assert!(decode_response(LoginRoute::OidcLoginStart, &encoded_resp).is_err());
    }
}

#[test]
fn constants_and_enrol_binding_and_oversize_limits() {
    assert_eq!(CONTENT_TYPE, "application/cbor");
    assert_eq!(MAX_BODY_BYTES, 64 * 1024);
    assert_eq!(MAX_TEXT_BYTES, 4096);

    let empty_map = encode_canonical(&Value::Map(Vec::new())).expect("empty map");
    assert!(decode_request(LoginRoute::EnrolBinding, &empty_map).is_err());

    let oversize = vec![0u8; MAX_BODY_BYTES + 1];
    assert!(decode_request(LoginRoute::OidcLoginStart, &oversize).is_err());
    assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &oversize).is_err());
}
