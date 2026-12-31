//! Cross-module property-based integration tests spanning `login_wire`,
//! `login_client` (`LoginHttpClient`), and `oidc_http` (`ProviderEndpoints`,
//! `discovery_url`).
//!
//! ABI drift-audit scope (Run 220, 2026-12-31T09:06:29Z):
//! Pure Rust cross-module property-based integration test suite covering `login_wire`,
//! `login_client`, and `oidc_http`; defines no `extern "C"` FFI exports, host shims,
//! or Roc platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

use id_store::LoginHttpClient;
use id_store::login_authorizer::{LoginRequest, LoginResponse, LoginRoute};
use id_store::login_wire::{
    MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, decode_response, encode_request,
    encode_response,
};
use id_store::oidc_http::{ProviderEndpoints, discovery_url};
use proptest::prelude::*;
use serde_json::json;

fn non_empty_wire_text() -> BoxedStrategy<String> {
    proptest::string::string_regex("[A-Za-z0-9._~:/-]{1,128}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("fallback-token".to_owned()).boxed())
}

fn host_label() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z][a-z0-9-]{1,16}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("example".to_owned()).boxed())
}

fn path_segment() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z0-9_-]{1,16}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("auth".to_owned()).boxed())
}

fn https_origin() -> BoxedStrategy<String> {
    (host_label(), host_label())
        .prop_map(|(sub, dom)| format!("https://{sub}.{dom}.example"))
        .boxed()
}

fn loopback_http_origin() -> BoxedStrategy<String> {
    (
        prop_oneof![Just("localhost"), Just("127.0.0.1"), Just("[::1]")],
        1024u16..65535u16,
    )
        .prop_map(|(host, port)| format!("http://{host}:{port}"))
        .boxed()
}

fn valid_origin() -> BoxedStrategy<String> {
    prop_oneof![https_origin(), loopback_http_origin()].boxed()
}

proptest! {
    /// Verifies that `OidcLoginFinish` and `OpaqueLoginFinish` requests round-trip
    /// losslessly through `login_wire::encode_request` / `decode_request` and
    /// produce identical canonical CBOR bytes on re-encoding.
    #[test]
    fn prop_login_wire_oidc_and_opaque_request_roundtrip(
        state in non_empty_wire_text(),
        code in non_empty_wire_text(),
        handle in non_empty_wire_text(),
        finalization in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let oidc_req = LoginRequest::OidcLoginFinish {
            state: state.clone(),
            code: code.clone(),
        };
        let Ok((oidc_route, oidc_bytes)) = encode_request(&oidc_req) else {
            return Err(TestCaseError::fail("encode_request failed for valid OidcLoginFinish"));
        };
        prop_assert_eq!(oidc_route, LoginRoute::OidcLoginFinish);
        let Ok(oidc_decoded) = decode_request(oidc_route, &oidc_bytes) else {
            return Err(TestCaseError::fail("decode_request failed for encoded OidcLoginFinish"));
        };
        match &oidc_decoded {
            LoginRequest::OidcLoginFinish {
                state: dec_state,
                code: dec_code,
            } => {
                prop_assert_eq!(dec_state, &state);
                prop_assert_eq!(dec_code, &code);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected OidcLoginFinish, got {other:?}"
                )));
            }
        }
        let Ok((_, oidc_reencoded)) = encode_request(&oidc_decoded) else {
            return Err(TestCaseError::fail("re-encode failed for decoded OidcLoginFinish"));
        };
        prop_assert_eq!(oidc_bytes, oidc_reencoded);

        let opaque_req = LoginRequest::OpaqueLoginFinish {
            handle: handle.clone(),
            finalization: finalization.clone(),
        };
        let Ok((opaque_route, opaque_bytes)) = encode_request(&opaque_req) else {
            return Err(TestCaseError::fail("encode_request failed for valid OpaqueLoginFinish"));
        };
        prop_assert_eq!(opaque_route, LoginRoute::OpaqueLoginFinish);
        let Ok(opaque_decoded) = decode_request(opaque_route, &opaque_bytes) else {
            return Err(TestCaseError::fail("decode_request failed for encoded OpaqueLoginFinish"));
        };
        match &opaque_decoded {
            LoginRequest::OpaqueLoginFinish {
                handle: dec_handle,
                finalization: dec_fin,
            } => {
                prop_assert_eq!(dec_handle, &handle);
                prop_assert_eq!(dec_fin, &finalization);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected OpaqueLoginFinish, got {other:?}"
                )));
            }
        }
        let Ok((_, opaque_reencoded)) = encode_request(&opaque_decoded) else {
            return Err(TestCaseError::fail("re-encode failed for decoded OpaqueLoginFinish"));
        };
        prop_assert_eq!(opaque_bytes, opaque_reencoded);
    }

    /// Verifies canonical CBOR round-trip and re-encode determinism across
    /// OIDC and OPAQUE `LoginResponse` variants.
    #[test]
    fn prop_login_wire_response_roundtrip_and_canonical_determinism(
        auth_url in https_origin(),
        state in non_empty_wire_text(),
        handle in non_empty_wire_text(),
        session in non_empty_wire_text(),
        payload in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let cases = [
            (
                LoginRoute::OidcLoginStart,
                LoginResponse::OidcLoginStarted {
                    authorization_url: auth_url,
                    state,
                },
            ),
            (
                LoginRoute::OpaqueLoginStart,
                LoginResponse::OpaqueLoginStarted {
                    handle,
                    response: payload.clone(),
                },
            ),
            (
                LoginRoute::OpaqueLoginFinish,
                LoginResponse::OpaqueLoggedIn {
                    session,
                    wrapped_id_key: payload.clone(),
                },
            ),
            (
                LoginRoute::OpaqueRegistrationStart,
                LoginResponse::OpaqueRegistrationResponse(payload),
            ),
        ];

        for (route, response) in cases {
            let Ok(encoded) = encode_response(&response) else {
                return Err(TestCaseError::fail(format!(
                    "encode_response failed for {route:?}"
                )));
            };
            let Ok(decoded) = decode_response(route, &encoded) else {
                return Err(TestCaseError::fail(format!(
                    "decode_response failed for {route:?}"
                )));
            };
            prop_assert_eq!(&decoded, &response);
            let Ok(reencoded) = encode_response(&decoded) else {
                return Err(TestCaseError::fail(format!(
                    "re-encode failed for {route:?}"
                )));
            };
            prop_assert_eq!(encoded, reencoded);
        }
    }

    /// Verifies that `login_wire` enforces `MAX_BODY_BYTES`, refuses empty or
    /// `> MAX_TEXT_BYTES` text fields on decode, and refuses `LoginRoute::EnrolBinding`.
    #[test]
    fn prop_login_wire_rejects_oversize_and_empty_text_boundaries(
        extra_bytes in 1usize..64usize,
        extra_text in 1usize..64usize,
        code in non_empty_wire_text(),
    ) {
        let oversized = vec![0xa0u8; MAX_BODY_BYTES + extra_bytes];
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &oversized).is_err());
        prop_assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &oversized).is_err());

        // POST /login/bindings has no wire form even for an empty canonical CBOR map.
        prop_assert!(decode_request(LoginRoute::EnrolBinding, &[0xa0]).is_err());

        // Empty text field must be rejected by decode_request.
        let empty_state = LoginRequest::OidcLoginFinish {
            state: String::new(),
            code: code.clone(),
        };
        if let Ok((route, bytes)) = encode_request(&empty_state) {
            prop_assert!(decode_request(route, &bytes).is_err());
        }

        // Over-limit text field (> MAX_TEXT_BYTES) must be rejected by decode_request.
        let long_state = LoginRequest::OidcLoginFinish {
            state: "s".repeat(MAX_TEXT_BYTES + extra_text),
            code,
        };
        if let Ok((route, bytes)) = encode_request(&long_state) {
            prop_assert!(decode_request(route, &bytes).is_err());
        }
    }

    /// Verifies `LoginHttpClient::new` URL security policy, trailing-slash
    /// normalization, `Debug` safety, and rejection of insecure or query/fragment URLs.
    #[test]
    fn prop_login_http_client_url_policy_and_trailing_slash_normalization(
        origin in valid_origin(),
        prefix in path_segment(),
        trailing_slashes in 0usize..5usize,
        bad_host in host_label(),
        bad_suffix in prop_oneof![Just("?a=1"), Just("#frag")],
    ) {
        let canonical = format!("{origin}/{prefix}");
        let with_slashes = format!("{canonical}{}", "/".repeat(trailing_slashes));

        let Ok(client) = LoginHttpClient::new(&with_slashes) else {
            return Err(TestCaseError::fail(format!(
                "LoginHttpClient::new rejected valid URL {with_slashes}"
            )));
        };
        prop_assert_eq!(client.base_url(), canonical.as_str());
        let debug_repr = format!("{client:?}");
        prop_assert!(debug_repr.contains("LoginHttpClient"));

        // Non-loopback plain HTTP must be rejected.
        let insecure = format!("http://{bad_host}.example/{prefix}");
        prop_assert!(LoginHttpClient::new(&insecure).is_err());

        // Query or fragment in base URL must be rejected.
        let with_query_or_frag = format!("{canonical}{bad_suffix}");
        prop_assert!(LoginHttpClient::new(&with_query_or_frag).is_err());
    }

    /// Verifies `oidc_http::discovery_url` normalization and `ProviderEndpoints::parse`
    /// issuer-matching and endpoint URL security enforcement.
    #[test]
    fn prop_oidc_discovery_url_and_provider_endpoints_parse_roundtrip(
        issuer in valid_origin(),
        other_host in host_label(),
        trailing_slashes in 0usize..5usize,
        auth_seg in path_segment(),
        token_seg in path_segment(),
        jwks_seg in path_segment(),
    ) {
        let with_slashes = format!("{issuer}{}", "/".repeat(trailing_slashes));
        let disc = discovery_url(&with_slashes);
        prop_assert_eq!(disc, format!("{issuer}/.well-known/openid-configuration"));

        let auth_ep = format!("{issuer}/{auth_seg}");
        let token_ep = format!("{issuer}/{token_seg}");
        let jwks_ep = format!("{issuer}/{jwks_seg}");

        let valid_doc = json!({
            "issuer": issuer,
            "authorization_endpoint": auth_ep,
            "token_endpoint": token_ep,
            "jwks_uri": jwks_ep,
        })
        .to_string();

        let Ok(parsed) = ProviderEndpoints::parse(&valid_doc, &issuer) else {
            return Err(TestCaseError::fail("ProviderEndpoints::parse rejected valid discovery doc"));
        };
        prop_assert_eq!(&parsed.issuer, &issuer);
        prop_assert_eq!(&parsed.authorization_endpoint, &auth_ep);
        prop_assert_eq!(&parsed.token_endpoint, &token_ep);
        prop_assert_eq!(&parsed.jwks_uri, &jwks_ep);

        // Issuer mismatch must fail.
        let wrong_issuer = format!("https://{other_host}.mismatch.example");
        prop_assert!(ProviderEndpoints::parse(&valid_doc, &wrong_issuer).is_err());

        // Insecure non-loopback HTTP token endpoint must fail.
        let bad_token_doc = json!({
            "issuer": issuer,
            "authorization_endpoint": auth_ep,
            "token_endpoint": format!("http://{other_host}.example/token"),
            "jwks_uri": jwks_ep,
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&bad_token_doc, &issuer).is_err());
    }

    /// Cross-module invariant: endpoints parsed via `oidc_http::ProviderEndpoints::parse`
    /// compose cleanly with `login_wire` OIDC start responses and share the same
    /// origin-security acceptance boundary as `LoginHttpClient::new`.
    #[test]
    fn prop_cross_module_oidc_start_response_wire_to_client_url_alignment(
        origin in valid_origin(),
        auth_seg in path_segment(),
        state in non_empty_wire_text(),
    ) {
        let doc = json!({
            "issuer": origin,
            "authorization_endpoint": format!("{origin}/{auth_seg}"),
            "token_endpoint": format!("{origin}/token"),
            "jwks_uri": format!("{origin}/jwks"),
        })
        .to_string();

        let Ok(endpoints) = ProviderEndpoints::parse(&doc, &origin) else {
            return Err(TestCaseError::fail("ProviderEndpoints::parse failed for valid origin"));
        };
        let Ok(client) = LoginHttpClient::new(&origin) else {
            return Err(TestCaseError::fail("LoginHttpClient::new failed for same valid origin"));
        };
        prop_assert_eq!(client.base_url(), endpoints.issuer.as_str());

        let auth_url = format!("{}?state={state}", endpoints.authorization_endpoint);
        let resp = LoginResponse::OidcLoginStarted {
            authorization_url: auth_url.clone(),
            state: state.clone(),
        };
        let Ok(wire_bytes) = encode_response(&resp) else {
            return Err(TestCaseError::fail("encode_response failed for OidcLoginStarted"));
        };
        let Ok(decoded) = decode_response(LoginRoute::OidcLoginStart, &wire_bytes) else {
            return Err(TestCaseError::fail("decode_response failed for OidcLoginStarted"));
        };
        prop_assert_eq!(
            decoded,
            LoginResponse::OidcLoginStarted {
                authorization_url: auth_url,
                state,
            }
        );
    }
}
