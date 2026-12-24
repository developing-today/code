#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::login_authorizer::{LoginRequest, LoginResponse, LoginRoute};
use id_store::login_wire::{
    CONTENT_TYPE, MAX_BODY_BYTES, decode_request, decode_response, encode_request, encode_response,
};

#[test]
fn constants_and_oidc_start_request_roundtrip() {
    assert_eq!(CONTENT_TYPE, "application/cbor");
    assert_eq!(MAX_BODY_BYTES, 64 * 1024);

    let (route, body) = encode_request(&LoginRequest::OidcLoginStart).unwrap();
    assert_eq!(route, LoginRoute::OidcLoginStart);
    let decoded = decode_request(route, &body).unwrap();
    assert!(matches!(decoded, LoginRequest::OidcLoginStart));
}

#[test]
fn oidc_start_response_roundtrip() {
    let resp = LoginResponse::OidcLoginStarted {
        authorization_url: "https://idp.example.com/auth?state=abc".to_owned(),
        state: "state-123".to_owned(),
    };
    let encoded = encode_response(&resp).unwrap();
    let decoded = decode_response(LoginRoute::OidcLoginStart, &encoded).unwrap();
    assert_eq!(decoded, resp);
}

#[test]
fn decode_request_refuses_enrol_binding_and_oversize_bodies() {
    let (_, empty_map) = encode_request(&LoginRequest::OidcLoginStart).unwrap();
    assert!(decode_request(LoginRoute::EnrolBinding, &empty_map).is_err());

    let huge = vec![0u8; MAX_BODY_BYTES + 1];
    assert!(decode_request(LoginRoute::OidcLoginStart, &huge).is_err());
    assert!(decode_response(LoginRoute::OidcLoginStart, &huge).is_err());
}
