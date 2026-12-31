//! Property-based audit tests for `id_store::login_wire` CBOR codec invariants.
//!
//! Producer batch: `id-store-audit-login-wire-20261231-175143-v1`
//! Model: `Gemini` (runtime exposes only the generic name `Gemini`)
//! Timestamp: `2026-12-31T17:51:43Z` (`2026-12-31T11:51:43-06:00`)

use ed25519_dalek::SigningKey;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BindingStatement, ChallengePurpose, ChallengeResponse,
    CustodyProfile, SignedBinding,
};
use id_core::opaque_login::ClientUpload;
use id_store::login_authorizer::{LoginRequest, LoginResponse, LoginRoute};
use id_store::login_wire::{
    CONTENT_TYPE, MAX_BODY_BYTES, MAX_TEXT_BYTES, decode_request, decode_response, encode_request,
    encode_response,
};
use proptest::prelude::*;

fn arb_handle() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_.-]{0,24}"
}

fn arb_non_empty_text() -> impl Strategy<Value = String> {
    "[A-Za-z0-9._:/?=&-]{1,64}"
}

fn arb_small_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=128)
}

fn arb_key_seed() -> impl Strategy<Value = [u8; 32]> {
    any::<[u8; 32]>()
}

fn make_signed_binding(
    account: &AuthAccount,
    seed: &[u8; 32],
    recovery_commitment: [u8; 32],
) -> Result<SignedBinding, TestCaseError> {
    let key = SigningKey::from_bytes(seed);
    let statement = BindingStatement {
        id_public_key: key.verifying_key().to_bytes(),
        account: account.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment,
        generation: 1,
        prev: None,
    };
    SignedBinding::enrol(statement, &key)
        .map_err(|err| TestCaseError::fail(format!("SignedBinding::enrol failed: {err}")))
}

fn make_opaque_account(handle: &str) -> Result<AuthAccount, TestCaseError> {
    AuthAccount::opaque(handle)
        .map_err(|err| TestCaseError::fail(format!("AuthAccount::opaque failed: {err}")))
}

fn assert_request_roundtrip(
    request: &LoginRequest,
    expected_route: LoginRoute,
) -> Result<(), TestCaseError> {
    let (route, body) = encode_request(request)
        .map_err(|err| TestCaseError::fail(format!("encode_request failed: {err}")))?;
    prop_assert_eq!(route, expected_route);
    prop_assert!(body.len() <= MAX_BODY_BYTES);
    let decoded = decode_request(route, &body)
        .map_err(|err| TestCaseError::fail(format!("decode_request failed: {err}")))?;
    let (re_route, re_body) = encode_request(&decoded)
        .map_err(|err| TestCaseError::fail(format!("re-encode_request failed: {err}")))?;
    prop_assert_eq!(re_route, route);
    prop_assert_eq!(re_body, body);
    Ok(())
}

fn assert_response_roundtrip(
    route: LoginRoute,
    response: &LoginResponse,
) -> Result<(), TestCaseError> {
    let body = encode_response(response)
        .map_err(|err| TestCaseError::fail(format!("encode_response failed: {err}")))?;
    prop_assert!(body.len() <= MAX_BODY_BYTES);
    let decoded = decode_response(route, &body)
        .map_err(|err| TestCaseError::fail(format!("decode_response failed: {err}")))?;
    prop_assert_eq!(&decoded, response);
    Ok(())
}

proptest! {
    #[test]
    fn prop_request_roundtrip_is_canonical_and_route_consistent(
        handle in arb_handle(),
        seed in arb_key_seed(),
        recovery in arb_key_seed(),
        device_seed in arb_key_seed(),
        nonce in any::<[u8; 32]>(),
        sig_lo in any::<[u8; 32]>(),
        sig_hi in any::<[u8; 32]>(),
        payload_a in arb_small_bytes(),
        payload_b in arb_small_bytes(),
        token_a in arb_non_empty_text(),
        token_b in arb_non_empty_text(),
        use_authority in any::<bool>(),
    ) {
        prop_assert_eq!(CONTENT_TYPE, "application/cbor");

        let account = make_opaque_account(&handle)?;
        let signed = make_signed_binding(&account, &seed, recovery)?;
        let mut signature = [0u8; 64];
        signature[..32].copy_from_slice(&sig_lo);
        signature[32..].copy_from_slice(&sig_hi);
        let challenge_resp = ChallengeResponse { nonce, signature };

        assert_request_roundtrip(
            &LoginRequest::Update {
                signed: signed.clone(),
            },
            LoginRoute::UpdateBinding,
        )?;
        assert_request_roundtrip(
            &LoginRequest::Read {
                account: account.clone(),
            },
            LoginRoute::ReadBinding,
        )?;
        assert_request_roundtrip(
            &LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::PasswordReplacement,
            },
            LoginRoute::IssueChallenge,
        )?;
        assert_request_roundtrip(
            &LoginRequest::IssueChallenge {
                account: account.clone(),
                purpose: ChallengePurpose::DeviceEnrolment {
                    device_key: SigningKey::from_bytes(&device_seed)
                        .verifying_key()
                        .to_bytes(),
                    scope: vec![token_a.clone()],
                },
            },
            LoginRoute::IssueChallenge,
        )?;
        assert_request_roundtrip(
            &LoginRequest::VerifyChallenge {
                response: challenge_resp,
            },
            LoginRoute::VerifyChallenge,
        )?;
        assert_request_roundtrip(
            &LoginRequest::OpaqueRegistrationStart {
                account: account.clone(),
                request: payload_a.clone(),
            },
            LoginRoute::OpaqueRegistrationStart,
        )?;
        assert_request_roundtrip(
            &LoginRequest::OpaqueRegistrationFinish {
                account: account.clone(),
                upload: ClientUpload {
                    registration: payload_a.clone(),
                    wrapped_id_key: payload_b.clone(),
                },
                authority: if use_authority {
                    Some(challenge_resp)
                } else {
                    None
                },
            },
            LoginRoute::OpaqueRegistrationFinish,
        )?;
        assert_request_roundtrip(
            &LoginRequest::OpaqueLoginStart {
                account: account.clone(),
                request: payload_a.clone(),
            },
            LoginRoute::OpaqueLoginStart,
        )?;
        assert_request_roundtrip(
            &LoginRequest::OpaqueLoginFinish {
                handle: token_a.clone(),
                finalization: payload_b,
            },
            LoginRoute::OpaqueLoginFinish,
        )?;
        assert_request_roundtrip(&LoginRequest::OidcLoginStart, LoginRoute::OidcLoginStart)?;
        assert_request_roundtrip(
            &LoginRequest::OidcLoginFinish {
                state: token_a.clone(),
                code: token_b,
            },
            LoginRoute::OidcLoginFinish,
        )?;
        assert_request_roundtrip(
            &LoginRequest::EnrolWithSession {
                session: token_a,
                signed,
            },
            LoginRoute::EnrolWithSession,
        )?;
    }

    #[test]
    fn prop_response_roundtrip_preserves_equality(
        handle in arb_handle(),
        token_a in arb_non_empty_text(),
        token_b in arb_non_empty_text(),
        payload in arb_small_bytes(),
    ) {
        let account = make_opaque_account(&handle)?;

        assert_response_roundtrip(
            LoginRoute::ReadBinding,
            &LoginResponse::CurrentBinding(None),
        )?;
        assert_response_roundtrip(
            LoginRoute::OpaqueRegistrationStart,
            &LoginResponse::OpaqueRegistrationResponse(payload.clone()),
        )?;
        assert_response_roundtrip(
            LoginRoute::OpaqueRegistrationFinish,
            &LoginResponse::OpaqueRegistered,
        )?;
        assert_response_roundtrip(
            LoginRoute::OpaqueLoginStart,
            &LoginResponse::OpaqueLoginStarted {
                handle: token_a.clone(),
                response: payload.clone(),
            },
        )?;
        assert_response_roundtrip(
            LoginRoute::OpaqueLoginFinish,
            &LoginResponse::OpaqueLoggedIn {
                session: token_a.clone(),
                wrapped_id_key: payload,
            },
        )?;
        assert_response_roundtrip(
            LoginRoute::OidcLoginStart,
            &LoginResponse::OidcLoginStarted {
                authorization_url: token_a.clone(),
                state: token_b,
            },
        )?;
        assert_response_roundtrip(
            LoginRoute::OidcLoginFinish,
            &LoginResponse::OidcLoggedIn {
                session: token_a,
                account,
            },
        )?;
    }

    #[test]
    fn prop_enrol_binding_has_no_wire_form(
        handle in arb_handle(),
        seed in arb_key_seed(),
        recovery in arb_key_seed(),
        extra_key in arb_non_empty_text(),
    ) {
        let account = make_opaque_account(&handle)?;
        let signed = make_signed_binding(&account, &seed, recovery)?;
        let enrol = LoginRequest::Enrol {
            session: AuthenticatedAccount::from_verified_login(account),
            signed,
        };
        prop_assert!(encode_request(&enrol).is_err());

        let empty_map = encode_canonical(&Value::Map(Vec::new()))
            .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
        prop_assert!(decode_request(LoginRoute::EnrolBinding, &empty_map).is_err());

        let non_empty_map = encode_canonical(&Value::Map(vec![(
            Value::Text(extra_key),
            Value::Null,
        )]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
        prop_assert!(decode_request(LoginRoute::EnrolBinding, &non_empty_map).is_err());
    }

    #[test]
    fn prop_oversize_bodies_rejected_on_encode_and_decode(
        handle in arb_handle(),
        extra in 1usize..=64usize,
        fill_byte in any::<u8>(),
    ) {
        let account = make_opaque_account(&handle)?;
        let oversize = vec![fill_byte; MAX_BODY_BYTES + extra];

        prop_assert!(decode_request(LoginRoute::ReadBinding, &oversize).is_err());
        prop_assert!(decode_request(LoginRoute::OidcLoginStart, &oversize).is_err());
        prop_assert!(decode_response(LoginRoute::ReadBinding, &oversize).is_err());
        prop_assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &oversize).is_err());

        let oversize_req = LoginRequest::OpaqueRegistrationStart {
            account,
            request: oversize.clone(),
        };
        prop_assert!(encode_request(&oversize_req).is_err());

        let oversize_resp = LoginResponse::OpaqueRegistrationResponse(oversize);
        prop_assert!(encode_response(&oversize_resp).is_err());
    }

    #[test]
    fn prop_empty_and_oversize_text_fields_rejected_on_decode(
        valid_token in arb_non_empty_text(),
        extra in 1usize..=32usize,
    ) {
        let too_long = "a".repeat(MAX_TEXT_BYTES + extra);

        let empty_state = encode_canonical(&Value::Map(vec![
            (Value::Text("state".to_owned()), Value::Text(String::new())),
            (Value::Text("code".to_owned()), Value::Text(valid_token.clone())),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
        prop_assert!(decode_request(LoginRoute::OidcLoginFinish, &empty_state).is_err());

        let oversize_code = encode_canonical(&Value::Map(vec![
            (Value::Text("state".to_owned()), Value::Text(valid_token.clone())),
            (Value::Text("code".to_owned()), Value::Text(too_long.clone())),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
        prop_assert!(decode_request(LoginRoute::OidcLoginFinish, &oversize_code).is_err());

        let empty_url_resp = encode_canonical(&Value::Map(vec![
            (
                Value::Text("authorization_url".to_owned()),
                Value::Text(String::new()),
            ),
            (Value::Text("state".to_owned()), Value::Text(valid_token.clone())),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
        prop_assert!(decode_response(LoginRoute::OidcLoginStart, &empty_url_resp).is_err());

        let oversize_url_resp = encode_canonical(&Value::Map(vec![
            (
                Value::Text("authorization_url".to_owned()),
                Value::Text(too_long),
            ),
            (Value::Text("state".to_owned()), Value::Text(valid_token)),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
        prop_assert!(decode_response(LoginRoute::OidcLoginStart, &oversize_url_resp).is_err());
    }

    #[test]
    fn prop_unknown_fields_non_map_and_trailing_bytes_rejected(
        handle in arb_handle(),
        extra_suffix in "[a-z0-9_]{1,16}",
        trailing_byte in any::<u8>(),
        raw_bytes in arb_small_bytes(),
    ) {
        let account = make_opaque_account(&handle)?;
        let (route, mut body) = encode_request(&LoginRequest::Read {
            account: account.clone(),
        })
        .map_err(|err| TestCaseError::fail(format!("encode_request failed: {err}")))?;

        // Trailing bytes must be rejected.
        body.push(trailing_byte);
        prop_assert!(decode_request(route, &body).is_err());

        // Unknown extra field must be rejected.
        let extra_key = format!("audit_extra_{extra_suffix}");
        let with_extra = encode_canonical(&Value::Map(vec![
            (Value::Text("account".to_owned()), account.to_wire()),
            (Value::Text(extra_key), Value::Null),
        ]))
        .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
        prop_assert!(decode_request(LoginRoute::ReadBinding, &with_extra).is_err());

        // Non-map CBOR values must be rejected.
        for non_map in [
            Value::Null,
            Value::Bytes(raw_bytes),
            Value::Text(handle),
            Value::Array(Vec::new()),
        ] {
            let encoded = encode_canonical(&non_map)
                .map_err(|err| TestCaseError::fail(format!("encode_canonical failed: {err}")))?;
            prop_assert!(decode_request(LoginRoute::OidcLoginStart, &encoded).is_err());
            prop_assert!(decode_response(LoginRoute::OpaqueRegistrationFinish, &encoded).is_err());
        }
    }

    #[test]
    fn prop_cross_route_mismatch_rejected(
        token_a in arb_non_empty_text(),
        token_b in arb_non_empty_text(),
        payload in arb_small_bytes(),
    ) {
        let (_, oidc_finish_body) = encode_request(&LoginRequest::OidcLoginFinish {
            state: token_a.clone(),
            code: token_b,
        })
        .map_err(|err| TestCaseError::fail(format!("encode_request failed: {err}")))?;

        for wrong_route in [
            LoginRoute::ReadBinding,
            LoginRoute::OidcLoginStart,
            LoginRoute::OpaqueLoginFinish,
            LoginRoute::VerifyChallenge,
        ] {
            prop_assert!(decode_request(wrong_route, &oidc_finish_body).is_err());
        }

        let login_started_body = encode_response(&LoginResponse::OpaqueLoginStarted {
            handle: token_a,
            response: payload,
        })
        .map_err(|err| TestCaseError::fail(format!("encode_response failed: {err}")))?;

        for wrong_route in [
            LoginRoute::OpaqueLoginFinish,
            LoginRoute::OidcLoginStart,
            LoginRoute::OpaqueRegistrationFinish,
            LoginRoute::ReadBinding,
        ] {
            prop_assert!(decode_response(wrong_route, &login_started_body).is_err());
        }
    }
}
