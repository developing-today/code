#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::login_authorizer::{LoginRequest, LoginRoute};
use id_store::login_wire::{
    CONTENT_TYPE, MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, encode_request,
};

#[test]
fn login_wire_constants_and_oidc_roundtrips() {
    assert_eq!(CONTENT_TYPE, "application/cbor");
    assert_eq!(MAX_BODY_BYTES, 64 * 1024);
    assert_eq!(MAX_TEXT_BYTES, 4096);

    let (route, bytes) = encode_request(&LoginRequest::OidcLoginStart).unwrap();
    assert_eq!(route, LoginRoute::OidcLoginStart);
    assert!(matches!(
        decode_request(route, &bytes).unwrap(),
        LoginRequest::OidcLoginStart
    ));

    let finish = LoginRequest::OidcLoginFinish {
        state: "state-123".to_owned(),
        code: "code-456".to_owned(),
    };
    let (finish_route, finish_bytes) = encode_request(&finish).unwrap();
    assert_eq!(finish_route, LoginRoute::OidcLoginFinish);
    assert!(matches!(
        decode_request(finish_route, &finish_bytes).unwrap(),
        LoginRequest::OidcLoginFinish { ref state, ref code }
            if state == "state-123" && code == "code-456"
    ));
    let _ = &finish;
}

#[test]
fn login_wire_rejects_enrol_route_and_oversized_body() {
    assert!(decode_request(LoginRoute::EnrolBinding, &[]).is_err());
    let oversized = vec![0u8; MAX_BODY_BYTES + 1];
    assert!(decode_request(LoginRoute::OidcLoginStart, &oversized).is_err());
}
